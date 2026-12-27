// Windows, Herdr Core 0.1.23. Run only with a direct CLI, not a launcher.
// The driver owns the child process. No clipboard access, Enter, or hc send.
const { execFileSync, spawn } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { setTimeout: sleep } = require("node:timers/promises");

const [, , binary, variant, samples = "5"] = process.argv;
const standard = samples === "default";
const parent = process.env.HC_TERMINAL_ID;
if (!parent || !binary || !["native", "auto"].includes(variant) || !(standard || /^[1-9]$/.test(samples))) {
  throw Error("Run in Herdr: node tests/bench-herdr.cjs <codex.exe> native|auto [1-9|default]");
}
const hc = path.join(process.env.LOCALAPPDATA, "Programs/herdr-core/hc.exe");
const call = (...args) => execFileSync(hc, args, { encoding: "utf8" }).trim();
const get = id => JSON.parse(call("get", id));
const owner = get(parent);
if (owner.address !== parent || owner.state !== "live") throw Error("No live parent terminal");
const name = "paste-" + randomUUID().slice(0, 8);
const dir = path.join(__dirname, "../.local", name);
const driver = path.join(dir, "screen.exe");
const status = path.join(dir, "status");
fs.mkdirSync(dir, { recursive: true });
execFileSync("rustc", ["--edition=2021", "-O", path.join(__dirname, "screen.rs"), "-o", driver]);
const launched = call("run", "--bg", "--parent", parent, "--no-notify", "--name", name,
  "--cwd", dir, "--", driver, fs.realpathSync(binary), status, "herdr-" + variant, standard ? "default" : "inline");
const child = get(name);
if (child.parent !== parent || !launched.includes(child.address) || child.state !== "live") {
  throw Error("Unexpected test terminal");
}

// The same DATA stream carries the paste and the returning screen updates.
// Channel zero uses JSON-RPC. Terminal frames have a nine-byte LE header.
const pipe = spawn(hc, ["connect"], { stdio: ["pipe", "pipe", "inherit"] });
const rpc = (id, method, params) => JSON.stringify({ jsonrpc: "2.0", id, method, params });
function frame(channel, kind, payload) {
  const data = Buffer.from(payload);
  const bytes = Buffer.alloc(9 + data.length);
  bytes.writeUInt32LE(channel);
  bytes[4] = kind;
  bytes.writeUInt32LE(data.length, 5);
  data.copy(bytes, 9);
  return bytes;
}

let buffer = Buffer.alloc(0), framed = false, channel, output = "", onPaint;
pipe.stdout.on("data", chunk => {
  buffer = Buffer.concat([buffer, chunk]);
  if (!framed) {
    const end = buffer.indexOf(10);
    if (end < 0) return;
    if (!JSON.parse(buffer.subarray(0, end)).result) throw Error("Herdr handshake failed");
    buffer = buffer.subarray(end + 1);
    framed = true;
    pipe.stdin.write(frame(0, 0, rpc(2, "terminal.attach", {
      terminal: child.address, caller: parent, cols: 128, rows: 42,
    })));
  }
  while (buffer.length >= 9) {
    const id = buffer.readUInt32LE(), kind = buffer[4], n = buffer.readUInt32LE(5);
    if (buffer.length < 9 + n) break;
    const payload = buffer.subarray(9, 9 + n);
    buffer = buffer.subarray(9 + n);
    if (!id) {
      const reply = JSON.parse(payload);
      if (reply.error) throw Error(reply.error.message);
      if (reply.id === 2) channel = reply.result.channel;
    } else if (id === channel && kind === 0) {
      output += payload.toString();
      onPaint?.();
      const credit = Buffer.alloc(4);
      credit.writeUInt32LE(n);
      pipe.stdin.write(frame(id, 1, credit));
    }
  }
});
pipe.stdin.write(rpc(1, "hello", { framed: true }) + "\n");

function paste(text, expected) {
  const bytes = frame(channel, 0, "\x1b[200~" + text + "\x1b[201~");
  output = "";
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      onPaint = undefined;
      const counters = output.match(/Pasted Content \d+ chars/g);
      reject(Error("Missing " + expected + ", counters " + JSON.stringify(counters)));
    }, standard ? 35000 : 6000);
    onPaint = () => {
      const end = performance.now();
      if (output.replace(/\x1b\[[\d;:?<>! ]*[a-zA-Z~]/g, "").includes(expected)) {
        onPaint = undefined;
        clearTimeout(timeout);
        resolve(end - start);
      }
    };
    const start = performance.now();
    pipe.stdin.write(bytes);
  });
}

async function measure() {
  let state;
  for (let i = 0; i < 250; i++) {
    await sleep(50);
    if (fs.existsSync(status)) state = fs.readFileSync(status, "utf8");
    if (channel && state?.startsWith("ready")) break;
  }
  console.log(call("--version"), child.address, variant, state);
  if (!channel || !state?.includes("vt=" + (variant === "auto")) ||
      output.lastIndexOf("\x1b[?2004h") <= output.lastIndexOf("\x1b[?2004l")) {
    throw Error("Expected input mode is unavailable");
  }
  await paste("testmark", "testmark");
  await sleep(350);
  const cases = standard ? [["ASCII", "abcd", 16384]] : [
    ["ASCII", "abcd", 2048], ["ASCII", "abcd", 8192], ["ASCII", "abcd", 16384],
    ["mixed", "abЯ😄中\t~\r", 16384],
  ];
  for (const [label, unit, count] of cases) {
    const text = unit.repeat(count / Array.from(unit).length);
    const times = [];
    for (let i = 0; i < (!standard && count === 16384 ? Number(samples) : 1); i++) {
      const ms = await paste(text, "Pasted Content " + count + " chars");
      times.push(Number(ms.toFixed(2)));
      await sleep(280);
      pipe.stdin.write(frame(channel, 0, "\x7f"));
      await sleep(240);
    }
    times.sort((a, b) => a - b);
    const median = (times[times.length >> 1] + times[(times.length - 1) >> 1]) / 2;
    console.log(label, count, "ms", times, "median", median);
  }
}

measure().catch(error => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  fs.writeFileSync(status + ".done", "");
  pipe.stdin.end();
});
