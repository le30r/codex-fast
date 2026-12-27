// Run only as the sole process in a fresh terminal. No Enter, clipboard or user profile.
use std::{
    env,
    fs::{self, OpenOptions},
    os::windows::io::{AsRawHandle, RawHandle},
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};
#[repr(C)]
struct Record {
    kind: u32,
    down: u32,
    repeat: u16,
    vk: u16,
    scan: u16,
    ch: u16,
    flags: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn GetConsoleProcessList(p: *mut u32, n: u32) -> u32;
    fn GetConsoleMode(h: RawHandle, m: *mut u32) -> i32;
    fn GetConsoleScreenBufferInfo(h: RawHandle, i: *mut i16) -> i32;
    fn ReadConsoleOutputCharacterW(
        h: RawHandle,
        p: *mut u16,
        n: u32,
        pos: u32,
        out: *mut u32,
    ) -> i32;
    fn WriteConsoleInputW(h: RawHandle, p: *const Record, n: u32, out: *mut u32) -> i32;
    fn FreeConsole() -> i32;
    fn AllocConsole() -> i32;
}
fn screen(h: RawHandle) -> String {
    let mut i = [0i16; 11];
    unsafe {
        assert_ne!(GetConsoleScreenBufferInfo(h, i.as_mut_ptr()), 0);
    }
    let mut buf = vec![0u16; i[0] as usize * (i[8] - i[6] + 1) as usize];
    let mut n = 0;
    unsafe {
        assert_ne!(
            ReadConsoleOutputCharacterW(
                h,
                buf.as_mut_ptr(),
                buf.len() as _,
                (i[6] as u32) << 16,
                &mut n
            ),
            0
        );
    }
    String::from_utf16_lossy(&buf[..n as usize])
}
fn main() {
    let a: Vec<_> = env::args().collect();
    let dest = &a[2];
    fs::write(dest, "starting").unwrap();
    if a[3] == "private" {
        unsafe {
            FreeConsole();
            assert_ne!(AllocConsole(), 0);
        }
    }
    if unsafe { GetConsoleProcessList([0; 4].as_mut_ptr(), 4) } != 1 {
        fs::write(dest, "shared console").unwrap();
        return;
    }
    let open = |p: &str| OpenOptions::new().read(true).write(true).open(p).unwrap();
    let input = open("CONIN$");
    let output = open("CONOUT$");
    let home = env::temp_dir().join(format!("codex-fast-ui-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let work = home.join("empty");
    fs::create_dir(&work).unwrap();
    fs::write(
        home.join("config.toml"),
        format!(
            r#"model_provider="localtest"
model="local-test"
check_for_update_on_startup=false
[model_providers.localtest]
name="localtest"
base_url="http://127.0.0.1:9/v1"
wire_api="responses"
requires_openai_auth=false
[projects.'{}']
trust_level="trusted"
"#,
            work.display()
        ),
    )
    .unwrap();
    let mut cmd = Command::new(&a[1]);
    for (name, _) in env::vars_os() {
        let key = name.to_string_lossy().to_ascii_uppercase();
        if key.starts_with("HC_") || key.starts_with("HERDR_") || key.starts_with("CODEX_") {
            cmd.env_remove(name);
        }
    }
    let mut cli = cmd
        .current_dir(&work)
        .env("CODEX_HOME", &home)
        .args(["--no-daemon", "--no-alt-screen"])
        .stdin(open("CONIN$"))
        .stdout(open("CONOUT$"))
        .stderr(open("CONOUT$"))
        .spawn()
        .unwrap();
    let read = || screen(output.as_raw_handle());
    sleep(Duration::from_secs(5));
    let mut mode = 0;
    unsafe {
        GetConsoleMode(input.as_raw_handle(), &mut mode);
    }
    let vt = mode & 512 != 0;
    let mut report = format!("mode={mode} vt={vt} ");
    if cli.try_wait().unwrap().is_none() {
        let inject = |s: &str| {
            let records: Vec<_> = s
                .encode_utf16()
                .map(|ch| Record {
                    kind: 1,
                    down: 1,
                    repeat: 1,
                    vk: 0,
                    scan: 0,
                    ch,
                    flags: 0,
                })
                .collect();
            for chunk in records.chunks(2048) {
                let mut n = 0;
                unsafe {
                    assert_ne!(
                        WriteConsoleInputW(
                            input.as_raw_handle(),
                            chunk.as_ptr(),
                            chunk.len() as _,
                            &mut n
                        ),
                        0
                    );
                }
                assert_eq!(n as usize, chunk.len());
            }
        };
        inject(if vt {
            "\x1b[200~testmark\x1b[201~"
        } else {
            "testmark"
        });
        sleep(Duration::from_millis(1300));
        if read().contains("testmark") {
            for n in [2048, 8192, 16384] {
                let s = "abcd".repeat(n / 4);
                let frame = if vt {
                    format!("\x1b[200~{s}\x1b[201~")
                } else {
                    s
                };
                let expected = format!("Pasted Content {n} chars");
                let t = Instant::now();
                inject(&frame);
                while t.elapsed().as_secs() < 15 && !read().contains(&expected) {
                    sleep(Duration::from_millis(5))
                }
                report += &format!("{n}={}ms ", t.elapsed().as_millis());
                if !read().contains(&expected) {
                    report += "no exact placeholder";
                    break;
                }
                sleep(Duration::from_millis(350));
            }
        } else {
            report += "draft not detected"
        }
        if report.contains("not detected") || report.contains("no exact") {
            report += &read().split_whitespace().collect::<Vec<_>>().join(" ");
        }
        let _ = cli.kill();
        let _ = cli.wait();
    } else {
        report += &read();
    }
    fs::write(dest, report).unwrap();
}
