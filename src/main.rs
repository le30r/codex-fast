use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{self, Command},
    time::{SystemTime, UNIX_EPOCH},
};
const REPO: &str = "le30r/codex-fast";
#[cfg(windows)]
const PLATFORM: &str = "x86_64-pc-windows-msvc";
#[cfg(target_os = "macos")]
const PLATFORM: &str = "aarch64-apple-darwin";
fn exe(s: &str) -> String {
    format!("{s}{}", env::consts::EXE_SUFFIX)
}
fn check(c: &mut Command) -> Result<()> {
    ensure!(
        c.status()?.success(),
        "{} failed",
        c.get_program().to_string_lossy()
    );
    Ok(())
}
fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn version(s: &str) -> Result<[u32; 4]> {
    let nums: Vec<_> = s.split('.').map(str::parse).collect::<Result<_, _>>()?;
    ensure!(
        nums.len() == 4 && s.bytes().all(|b| b.is_ascii_digit() || b == b'.'),
        "invalid version"
    );
    Ok([nums[0], nums[1], nums[2], nums[3]])
}
fn state() -> Result<Vec<String>> {
    if !Path::new("active").try_exists()? {
        return Ok(vec![]);
    }
    let s = fs::read_to_string("active")?;
    s.lines()
        .map(|l| {
            version(l)?;
            Ok(l.to_owned())
        })
        .collect()
}
fn activate(new: &str, old: &str) -> Result<()> {
    version(new)?;
    let tmp = format!("state-{}.tmp", stamp());
    let mut f = File::create_new(&tmp)?;
    writeln!(f, "{new}")?;
    if !old.is_empty() {
        version(old)?;
        writeln!(f, "{old}")?
    }
    f.sync_all()?;
    drop(f);
    fs::rename(tmp, "active")?;
    println!("Active {new}, previous {old}");
    Ok(())
}
fn dir(id: &str) -> PathBuf {
    Path::new("versions").join(id)
}
fn verify(root: &Path, id: &str) -> Result<()> {
    ensure!(
        fs::read_to_string(root.join("version"))?.trim() == id,
        "wrong package"
    );
    for name in [
        "codex",
        "codex-code-mode-host",
        "codex-exec-server",
        "codex-app-server",
        "codex-responses-api-proxy",
    ] {
        ensure!(root.join(exe(name)).is_file(), "missing {name}");
    }
    #[cfg(windows)]
    for name in [
        "codex-windows-sandbox-setup",
        "codex-command-runner",
        "codex-windows-sandbox-service",
        "bench-baseline",
        "bench-patched",
    ] {
        ensure!(root.join(exe(name)).is_file(), "missing {name}");
    }
    let cli = root.join(exe("codex"));
    let v = Command::new(&cli).arg("--version").output()?;
    ensure!(
        v.status.success()
            && String::from_utf8_lossy(&v.stdout).split_whitespace().last()
                == id.rsplit_once('.').map(|x| x.0),
        "CLI version mismatch"
    );
    ensure!(
        Command::new(cli).arg("--help").output()?.status.success(),
        "CLI smoke test"
    );
    Ok(())
}
#[cfg(windows)]
fn bench(root: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let mut times = vec![];
    for kind in ["baseline", "patched"] {
        let csv = env::current_dir()?.join(format!("logs/bench-{}-{kind}.csv", stamp()));
        let mut cmd = Command::new(root.join(exe(&format!("bench-{kind}"))));
        cmd.arg(&csv)
            .stdout(process::Stdio::null())
            .creation_flags(0x08000000);
        check(&mut cmd)?;
        let data = fs::read_to_string(csv)?;
        for (i, row) in data.lines().enumerate() {
            let (case, t) = row.rsplit_once(',').context("invalid measurement")?;
            let us = t.parse::<u64>()?;
            println!("{kind} {case}: {us} us");
            if kind == "baseline" {
                times.push((case.to_owned(), us))
            } else {
                let (expected, base) = times.get(i).context("unpaired sample")?;
                ensure!(expected == case, "unmatched inputs");
                if case.starts_with("large,")
                    || case.starts_with("code,")
                    || case.starts_with("vt,")
                {
                    ensure!(us < base * 2 + 2000, "input regression")
                }
            }
        }
        ensure!(data.lines().count() == 6, "incomplete benchmark")
    }
    Ok(())
}
#[cfg(target_os = "macos")]
fn bench(root: &Path) -> Result<()> {
    println!("Windows console patch not applicable. Testing native bracketed paste.");
    check(&mut Command::new(root.join("bench-vt")))
}
fn curl() -> Command {
    #[cfg(windows)]
    let mut c =
        Command::new(PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32/curl.exe"));
    #[cfg(unix)]
    let mut c = Command::new("/usr/bin/curl");
    c.args([
        "-qfsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--retry",
        "2",
        "--max-time",
        "900",
        "-A",
        "codex-fast",
    ]);
    c
}
fn latest(repo: &str) -> Result<serde_json::Value> {
    let out = curl()
        .arg(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .output()?;
    ensure!(out.status.success(), "GitHub release lookup failed");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    ensure!(
        v["draft"] == false && v["prerelease"] == false,
        "not stable"
    );
    Ok(v)
}
fn unpack(file: File, root: &Path) -> Result<()> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file).take(2_000_000_000));
    for e in tar.entries()? {
        let mut e = e?;
        let path = e.path()?.into_owned();
        let name = path.to_str().context("non utf8")?;
        ensure!(
            e.header().entry_type().is_file()
                && !name.starts_with('.')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
            "invalid archive member"
        );
        ensure!(!root.join(&path).try_exists()?, "duplicate entry");
        ensure!(e.unpack_in(root)?, "unsafe path");
    }
    Ok(())
}
fn artifact(release: &serde_json::Value, id: &str, root: &Path) -> Result<()> {
    let asset = format!("codex-fast-{PLATFORM}.tar.gz");
    let entry = release["assets"]
        .as_array()
        .context("missing assets")?
        .iter()
        .find(|x| x["name"] == asset)
        .context("no matching platform")?;
    let hash = entry["digest"].as_str().context("no GitHub digest")?;
    let tmp = root.join("package.tmp");
    check(
        curl()
            .arg(format!(
                "https://github.com/{REPO}/releases/download/fast-v{id}/{asset}"
            ))
            .arg("-o")
            .arg(&tmp),
    )?;
    let mut digest = Sha256::new();
    io::copy(&mut File::open(&tmp)?, &mut digest)?;
    ensure!(
        format!("sha256:{:x}", digest.finalize()) == hash,
        "checksum mismatch"
    );
    unpack(File::open(&tmp)?, root)?;
    fs::remove_file(tmp)?;
    #[cfg(target_os = "macos")]
    for name in [
        "codex",
        "codex-code-mode-host",
        "codex-exec-server",
        "codex-app-server",
        "codex-responses-api-proxy",
    ] {
        check(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict"])
                .arg(root.join(name)),
        )?;
    }
    Ok(())
}
fn powershell() -> Command {
    #[cfg(windows)]
    let mut c = Command::new(
        PathBuf::from(env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
    );
    #[cfg(unix)]
    let mut c = Command::new("pwsh");
    c.args(["-NoProfile", "-NonInteractive", "-File"]);
    c
}
fn update(old: &str, auto: bool) -> Result<()> {
    #[cfg(windows)]
    {
        let ps = PathBuf::from(env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        check(Command::new(ps).args(["-NoProfile","-NonInteractive","-Command","if ((New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {exit 1}"])).context("use a non-elevated terminal")?;
    }
    #[cfg(unix)]
    ensure!(
        Command::new("/usr/bin/id").arg("-u").output()?.stdout != b"0\n",
        "do not run as root"
    );
    let source = Path::new("source-mode").exists();
    let release = latest(if source { "openai/codex" } else { REPO })?;
    let tag = release["tag_name"].as_str().context("tag missing")?;
    let id = if source {
        format!(
            "{}.{}",
            tag.strip_prefix("rust-v").context("unstable tag")?,
            include_str!("../.github/revision").trim()
        )
    } else {
        tag.strip_prefix("fast-v")
            .context("invalid release")?
            .to_owned()
    };
    let next = version(&id)?;
    if !old.is_empty() && next <= version(old)? {
        println!("Already current: {old}");
        return Ok(());
    }
    if auto && fs::read_to_string("hold").unwrap_or_default().trim() == id {
        println!("Held after rollback: {id}");
        return Ok(());
    }
    let target = dir(&id);
    if !target.exists() {
        let stage = env::current_dir()?.join(format!("versions/stage-{}", stamp()));
        fs::create_dir_all(&stage)?;
        if source {
            check(
                powershell()
                    .arg("../scripts/package.ps1")
                    .arg(&id)
                    .arg(&stage)
                    .arg(if auto { "2" } else { "4" }),
            )?;
        } else {
            artifact(&release, &id, &stage)?
        }
        verify(&stage, &id)?;
        if source {
            bench(&stage)?
        }
        fs::rename(&stage, &target)?;
    }
    verify(&target, &id)?;
    activate(&id, old)
}

fn schedule(op: &str) -> Result<()> {
    #[cfg(windows)]
    {
        let path = env::current_dir()?.join("task.ps1");
        fs::write(&path, include_str!("../scripts/task.ps1"))?;
        check(powershell().arg(path).arg(op))
    }
    #[cfg(unix)]
    {
        check(Command::new("/bin/bash").args([
            "-c",
            include_str!("../scripts/task.sh"),
            "codex-fast",
            op,
        ]))
    }
}
fn manage(op: &str) -> Result<()> {
    fs::create_dir_all("logs")?;
    let mut lock = None;
    if matches!(op, "rollback" | "update" | "--fast-auto") {
        let file = File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open("update.lock")?;
        file.try_lock().context("update already running")?;
        lock = Some(file);
    }
    let ids = state()?;
    let current = ids.first().map_or("", String::as_str);
    match op {
        "auto-on" | "auto-off" => schedule(op)?,
        "update" | "--fast-auto" => update(current, op == "--fast-auto")?,
        "rollback" => {
            let previous = ids.get(1).context("no previous release")?;
            verify(&dir(previous), previous)?;
            fs::write("hold", current)?;
            activate(previous, current)?;
        }
        "status" | "doctor" => {
            println!(
                "codex-fast {} / {PLATFORM}\nActive {current} | previous {} | source mode {}",
                env!("CARGO_PKG_VERSION"),
                ids.get(1).map_or("-", String::as_str),
                Path::new("source-mode").exists()
            );
            println!(
                "{}",
                fs::read_to_string(dir(current).join("patches.txt")).unwrap_or_default()
            );
            schedule("status")?;
            if op == "doctor" {
                verify(&dir(current), current)?;
                for name in ["codex", "cargo", "git", "cmake", "curl"] {
                    if let Ok(o) = Command::new(name).arg("--version").output() {
                        println!(
                            "{name}: {}",
                            String::from_utf8_lossy(&o.stdout)
                                .lines()
                                .next()
                                .unwrap_or("?")
                        )
                    } else {
                        println!("{name}: not on PATH")
                    }
                }
                println!("Root: {}", env::current_dir()?.display());
            }
        }
        "bench" => bench(&dir(current))?,
        _ => bail!("unknown operation"),
    }
    drop(lock);
    Ok(())
}
#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
}
#[cfg(windows)]
extern "system" fn wait_for_child(event: u32) -> i32 {
    (event <= 1) as i32
}
fn run() -> Result<i32> {
    let root = env::current_exe()?
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let mut args: Vec<_> = env::args_os().skip(1).collect();
    let op = args.first().and_then(|a| a.to_str()).unwrap_or("");
    if args.len() == 1
        && matches!(
            op,
            "status"
                | "update"
                | "rollback"
                | "doctor"
                | "bench"
                | "auto-on"
                | "auto-off"
                | "--fast-auto"
        )
    {
        env::set_current_dir(root)?;
        if matches!(op, "update" | "--fast-auto") {
            fs::create_dir_all("logs")?;
            if env::var_os("CODEX_FAST_LOGGED").is_none() {
                let path = format!("logs/update-{}-{}.log", stamp(), process::id());
                let log = File::create_new(&path)?;
                let out = Command::new(env::current_exe()?)
                    .arg(op)
                    .env("CODEX_FAST_LOGGED", "1")
                    .stdout(log.try_clone()?)
                    .stderr(log.try_clone()?)
                    .status()?;
                if op == "update" {
                    println!("Log: {path}");
                    let data = String::from_utf8_lossy(&fs::read(path)?).into_owned();
                    for l in data
                        .lines()
                        .rev()
                        .take(6)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                    {
                        println!("{l}")
                    }
                }
                return Ok(out.code().unwrap_or(1));
            }
        }
        manage(op)?;
        return Ok(0);
    }
    if op == "--upstream" {
        args.remove(0);
    }
    let s = fs::read_to_string(root.join("active")).context("run codex-fast update first")?;
    let name = s.lines().next().context("empty state")?;
    version(name)?;
    let mut cmd = Command::new(root.join(dir(name)).join(exe("codex")));
    cmd.args(args);
    #[cfg(windows)]
    {
        unsafe {
            SetConsoleCtrlHandler(wait_for_child, 1);
        }
        Ok(cmd.status()?.code().unwrap_or(1))
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(cmd.exec().into())
    }
}
fn main() -> Result<()> {
    process::exit(run()?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn stable_only() {
        assert!(super::version("0.180.0.1").unwrap() > super::version("0.99.0.2").unwrap());
        for v in ["../a", "1.2.3-beta.1", "1.2.3", "+1.2.3.4"] {
            assert!(super::version(v).is_err())
        }
    }
}

#[cfg(test)]
#[path = "../patches/common/routing.rs"]
mod routing;
