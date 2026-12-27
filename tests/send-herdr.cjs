// Real hc send, private Core, synthetic sender and loopback Responses API.
const { execFile, execFileSync, spawn } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const fs = require("node:fs");
const http = require("node:http");
const path = require("node:path");
const { setTimeout: sleep } = require("node:timers/promises");
const run = require("node:util").promisify(execFile);
const hc = path.join(process.env.LOCALAPPDATA, "Programs/herdr-core/hc.exe");
const call = async (...args) => (await run(hc, args, { timeout: 30000 })).stdout.trim();
const get = async id => JSON.parse(await call("get", id));
const parent = process.env.HC_TERMINAL_ID;
const log = msg => fs.appendFileSync("results.log", msg + "\n");

async function controller() {
  const args = process.argv.slice(2);
  // A single binary runs the regression gate. Comparison mode also scores the controls.
  const [official, prev, current, rounds = "2", gaps = "0,50,150,200", modes = "official,prev,native,auto"] =
    args.length === 1 ? [null, null, args[0], "2", "0,200", "auto"] : args;
  if (!current || !/^[1-5]$/.test(rounds) || !/^(\d{1,3},)*\d{1,3}$/.test(gaps)) {
    throw Error("node tests/send-herdr.cjs [<official.exe> <.3.exe>] <.4.exe> [rounds] [gaps] [modes]");
  }
  const binaries = { official, prev, native: current, auto: current };
  const clients = modes.split(",").map(mode => {
    if (!Object.hasOwn(binaries, mode)) throw Error("Unknown mode " + mode);
    return [mode, fs.realpathSync(binaries[mode])];
  });
  const name = "send-" + randomUUID().replaceAll("-", "").slice(0, 12);
  const dir = path.join(__dirname, "../.local", name);
  fs.mkdirSync(path.join(dir, "herdr-core/templates"), { recursive: true });
  fs.writeFileSync(path.join(dir, "herdr-core/config.toml"), 'headless = "100x30"\n');
  console.log(dir);
  const driver = path.join(dir, "screen.exe");
  execFileSync("rustc", ["--edition=2021", "-O", path.join(__dirname, "screen.rs"), "-o", driver]);
  fs.writeFileSync(path.join(dir, "plan.json"), JSON.stringify({ clients, rounds, gaps }));
  for (const key of Object.keys(process.env)) {
    if (/^(HC_|HERDR_|CODEX_)/i.test(key)) delete process.env[key];
  }
  process.env.HC_SESSION = name;
  process.env.XDG_STATE_HOME = process.env.XDG_CONFIG_HOME = dir;
  const version = await call("--version");
  console.log(version);
  if (version !== "hc 0.1.23") throw Error("Check Core API and template defaults before testing");
  await call("server", "start");
  try {
    // This fixture is the root of a fresh Core. No caller from the user session.
    await call("run", "--bg", "--no-parent", "--name", "sender", "--cwd", dir, "--", process.execPath, __filename, "--sender");
    let offset = 0;
    while (true) {
      await sleep(500);
      const sender = await get("sender");
      const file = path.join(dir, "results.log");
      const data = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
      process.stdout.write(data.slice(offset));
      offset = data.length;
      if (sender.state !== "live") {
        if (sender.exit_code !== 0 || !data.endsWith("complete\n")) throw Error("Test failed");
        if (data.includes("MISS ")) process.exitCode = 1;
        break;
      }
    }
  } finally {
    await call("server", "stop");
  }
}

function respond(res, n) {
  const emit = obj => res.write("data: " + JSON.stringify(obj) + "\n\n");
  const response = { id: "resp_" + n, model: "local-test" };
  const item = { id: "msg_" + n, type: "message", role: "assistant", content: [] };
  const delta = "TESTDONE" + n;
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  emit({ type: "response.created", response });
  emit({ type: "response.output_item.added", output_index: 0, item });
  emit({ type: "response.output_text.delta", item_id: item.id, output_index: 0, content_index: 0, delta });
  return () => {
    if (res.destroyed) return; // A steering request can interrupt the first stream.
    item.status = "completed";
    item.content.push({ type: "output_text", text: delta });
    emit({ type: "response.output_item.done", output_index: 0, item });
    emit({ type: "response.completed", response: { ...response, status: "completed",
      usage: { input_tokens: 10, output_tokens: 5, total_tokens: 15 } } });
    res.end();
  };
}

async function until(test, ms) {
  const end = performance.now() + ms;
  do {
    if (await test()) return true;
    await sleep(25);
  } while (performance.now() < end);
  return false;
}

// On Windows Core reconstructs PATH from the registry. Only terminal.run
// exposes a per-child env override for the sh used by Core's templates.
async function template(name) {
  const pipe = spawn(hc, ["connect"], { timeout: 15000 });
  const lines = require("node:readline").createInterface({ input: pipe.stdout });
  const reply = lines[Symbol.asyncIterator]();
  try {
    async function rpc(id, method, params) {
      pipe.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
      const data = JSON.parse((await reply.next()).value);
      if (data.error) throw Error(data.error.message);
      return data.result;
    }
    await rpc(1, "hello", {});
    return JSON.stringify(await rpc(2, "terminal.run", {
      argv: [name], name, cwd: process.cwd(), parent, caller: parent, no_notify: true, wait: false,
      env: { PATH: "C:\\Program Files\\Git\\usr\\bin;" + process.env.PATH },
    }));
  } finally {
    lines.close();
    pipe.stdin.end();
  }
}

async function trial(mode, binary, gap, rounds) {
  const name = "test-" + randomUUID().slice(0, 8);
  const file = path.resolve(name);
  const rows = [];
  let hold = false, finish;
  const server = http.createServer(async (req, res) => {
    if (req.url !== "/v1/responses") return res.writeHead(404).end();
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const data = JSON.parse(Buffer.concat(chunks));
    const input = data.input;
    const message = input.findLast(m => m.role === "user");
    const text = message?.content.map(c => c.text).join("") ?? "";
    if (!data.tools?.length && text.startsWith("Generate a concise, single-line task title")) return respond(res, "title")();
    rows.push({ text, time: performance.now() });
    const done = respond(res, rows.length);
    if (hold) {
      hold = false;
      finish = done;
    } else done();
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  try {
    const variant = mode === "native" ? "herdr-native" : "herdr-auto";
    const args = ["./screen.exe", binary, file, variant, "default", String(server.address().port)];
    const cmd = args.map(a => "'" + a.replaceAll("\\", "/").replaceAll("'", "'\\''") + "'").join(" ");
    fs.writeFileSync("herdr-core/templates/" + name + ".md",
      "---\ncommand: exec " + cmd + "\npaste_gap_ms: " + gap + "\n---\n");
    const launch = gap !== 200 ? await template(name) : await call("run", "--bg", "--parent", parent, "--name", name,
      "--no-notify", "--cwd", process.cwd(), "--", path.resolve(args[0]), ...args.slice(1));
    const child = await get(name);
    const id = child.address;
    if (child.parent !== parent || child.state !== "live" || !launch.includes(id)) throw Error("Invalid target");
    await call("ls", "--table");
    const status = () => fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
    const read = () => call("read", id, "--lines", "12");
    const state = async () => (await get(id)).status?.state;
    if (!await until(() => status().startsWith("ready"), 10000)) throw Error(status() + " " + await read());
    if (!await until(async () => await state() === "idle", 10000)) throw Error("No initial idle");
    log([id, mode, gap, status(), await state()].join(" "));
    if (!status().includes("vt=" + (mode === "auto"))) throw Error(await read());
    let seq = 0, failed = 0;
    async function send(kind, body, active = false) {
      const prefix = "m" + (++seq) + " ";
      const payload = prefix + (kind === "long" ? "x".repeat(16384 - prefix.length) : body);
      const expected = '<hc from="' + parent + ' sender">' + payload + '</hc>';
      const start = performance.now();
      if (active && !finish) throw Error("No held stream");
      const accepted = () => rows.length >= seq;
      const sent = await call("send", id, payload);
      if (active) {
        // Observe an immediate steer if possible, then allow an ordinary queue to drain.
        log("while streaming " + await until(accepted, 1000));
        finish();
        finish = undefined;
      }
      const elapsed = () => Math.round(performance.now() - start);
      if (kind === "long" && !accepted()) {
        // Native may still be consuming keys after hc's started check times out.
        // Its counter may include the Enter as one extra newline.
        await until(async () => {
          if (accepted()) return true;
          const count = Number((await read()).match(/Pasted Content (\d+) chars/)?.[1]);
          return count === expected.length || count === expected.length + 1;
        }, 50000);
      }
      const ok = await until(accepted, Math.max(1000, 6000 - elapsed()));
      if (!ok) {
        const screen = await read();
        log("MISS " + [mode, gap, kind, seq, await state(), sent, screen.match(/Pasted Content [0-9]+ chars/)?.[0] ?? "draft"].join(" "));
        failed++;
        if (mode === "auto" || !["idle", "done"].includes(await state())) throw Error("No request");
        // The failure is final. Check the draft separately before reusing this test CLI.
        await call("keys", id, "enter");
        if (!await until(accepted, 5000)) throw Error("Diagnostic Enter failed");
      }
      const row = rows[seq - 1];
      if (row.text !== expected || rows.length !== seq) {
        throw Error(JSON.stringify([kind, expected.slice(0, 85), row.text.slice(0, 85), row.text.slice(-35), rows.length, seq]));
      }
      log([mode, gap, kind, seq, ok ? "ok" : "rescued", Math.round(row.time - start)].join(" "));
      if (!finish && !await until(async () => ["idle", "done"].includes(await state()), 5000)) throw Error("No idle " + await read());
    }
    for (let r = 0; r < rounds; r++) {
      await send("short", "OK");
      await send("ru", "Проверь передачу сообщения");
      await send("unicode", "漢字 🦀🙂 e\u0301");
      await send("lines", "first\nвторая строка\n\n四");
      await send("seq1", "one");
      await send("seq2", "two");
      await send("seq3", "three");
      hold = true;
      await send("hold", "start");
      if (await state() !== "working") throw Error("Not generating");
      await send("active", "следующее 🦀\nline 2", true);
      await send("long", "");
    }
    await sleep(400);
    if (rows.length !== seq) throw Error("Extra requests");
    log("total " + [mode, gap, seq - failed, seq].join(" "));
  } finally {
    finish?.();
    fs.writeFileSync(file + ".done", "");
    server.close();
    server.closeAllConnections();
  }
}

async function sender() {
  if (!/^send-[a-f0-9]{12}$/.test(process.env.HC_SESSION) || path.basename(process.cwd()) !== process.env.HC_SESSION) throw Error("Invalid session");
  const owner = await get(parent);
  if (owner.address !== parent || owner.name !== "sender" || owner.state !== "live") throw Error("Wrong parent");
  process.stdout.write("\x1b]7501;state=working:app=sender\x1b\\");
  const plan = JSON.parse(fs.readFileSync("plan.json"));
  for (const gap of plan.gaps.split(",").map(Number)) {
    for (const [mode, binary] of plan.clients) await trial(mode, binary, gap, Number(plan.rounds));
  }
  log("complete");
}

if (process.argv[2] === "--sender") sender().catch(e => { log(e.stack); process.exitCode = 1; });
else controller().catch(e => { console.error(e); process.exitCode = 1; });
