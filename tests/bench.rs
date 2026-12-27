use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::os::windows::io::AsRawHandle;
use std::{
    env, fs,
    time::{Duration, Instant},
};
use winapi::um::{consoleapi::*, wincon::*};

fn key(unit: u16, vk: u16, flags: u32, down: bool) -> INPUT_RECORD {
    let mut r = INPUT_RECORD::default();
    r.EventType = KEY_EVENT;
    unsafe {
        let k = r.Event.KeyEvent_mut();
        k.bKeyDown = down as i32;
        k.wRepeatCount = 1;
        k.wVirtualKeyCode = vk;
        k.dwControlKeyState = flags;
        *k.uChar.UnicodeChar_mut() = unit;
    }
    r
}
fn main() {
    let path = env::args().nth(1).unwrap();
    // The launcher gives us a private CREATE_NO_WINDOW console. Do not
    // allocate a new window, steal focus or inject into a shared terminal.
    let mut processes = [0; 2];
    unsafe {
        assert_eq!(GetConsoleProcessList(processes.as_mut_ptr(), 2), 1);
    }
    assert_eq!(processes[0], std::process::id());
    let input = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("CONIN$")
        .unwrap();
    let h = input.as_raw_handle().cast();
    unsafe {
        assert_ne!(
            winapi::um::processenv::SetStdHandle(winapi::um::winbase::STD_INPUT_HANDLE, h),
            0
        );
        assert_ne!(SetConsoleMode(h, 0), 0);
    }
    let mut report = String::new();
    for (name, data) in [
        ("typing", "abc".into()),
        ("prompt", "Проверь код\r你好 é 🧑‍💻\rКонец".into()),
        ("boundary", format!("{}🚀!", "x".repeat(1023))),
        (
            "code",
            "fn test() { println!(\"Привет 🌍\"); }\r".repeat(256),
        ),
        ("large", "let x = 42; // Кириллица 😀\r".repeat(2048)),
    ] {
        let mut records: Vec<_> = data
            .encode_utf16()
            .map(|u| {
                key(
                    u,
                    if u == 13 {
                        13
                    } else if name == "typing" {
                        u - 32
                    } else {
                        0
                    },
                    0,
                    true,
                )
            })
            .collect();
        records.extend([
            key(13, 13, 0, true),
            key(13, 13, SHIFT_PRESSED, true),
            key(26, 90, LEFT_CTRL_PRESSED, true),
            key(0, 37, LEFT_ALT_PRESSED, true),
            key(97, 65, 0, false),
        ]);
        let mut times = vec![];
        for _ in 0..5 {
            for chunk in records.chunks(2048) {
                let mut n = 0;
                unsafe {
                    assert_ne!(
                        WriteConsoleInputW(h, chunk.as_ptr(), chunk.len() as _, &mut n),
                        0
                    );
                }
                assert_eq!(n as usize, chunk.len());
            }
            let start = Instant::now();
            let next = || loop {
                assert!(event::poll(Duration::from_secs(2)).unwrap(), "missing key");
                if let Event::Key(k) = event::read().unwrap() {
                    break (k.code, k.modifiers, k.kind);
                }
            };
            let mut result = String::new();
            for _ in data.chars() {
                let (code, m, kind) = next();
                assert!(m.is_empty() && kind == KeyEventKind::Press, "unexpected event in {name}");
                result.push(match code {
                    KeyCode::Char(c) => c,
                    KeyCode::Enter => '\r',
                    _ => panic!("unexpected {code:?}"),
                });
            }
            assert!(result == data, "corruption: {name}");
            use KeyModifiers as M;
            for (code, m) in [
                (KeyCode::Enter, M::NONE),
                (KeyCode::Enter, M::SHIFT),
                (KeyCode::Char('z'), M::CONTROL),
                (KeyCode::Left, M::ALT),
            ] {
                assert_eq!(next(), (code, m, KeyEventKind::Press));
            }
            assert_eq!(next(), (KeyCode::Char('a'), M::NONE, KeyEventKind::Release));
            times.push(start.elapsed().as_micros());
            while event::poll(Duration::ZERO).unwrap() {
                assert!(!matches!(event::read().unwrap(), Event::Key(_)))
            }
        }
        times.sort();
        report += &format!("{name},{},{}\n", data.chars().count(), times[2]);
    }
    let send = |data: &str| {
        let records: Vec<_> = data.encode_utf16().map(|u| key(u, 0, 0, true)).collect();
        for chunk in records.chunks(2048) {
            let mut n = 0;
            unsafe {
                assert_ne!(
                    WriteConsoleInputW(h, chunk.as_ptr(), chunk.len() as _, &mut n),
                    0
                );
            }
            assert_eq!(n as usize, chunk.len());
        }
    };
    send("\x1b[?2004;1$y\x1b[?9001;2$y");
    assert!(
        event::prepare_windows_framed_paste(Duration::from_secs(2))
            .unwrap()
            .is_some()
    );
    unsafe {
        assert_ne!(SetConsoleMode(h, 512), 0);
    }
    let data = "Привет\r\n日本語 👩‍💻 abcdefghijklmnopqrstuvwxyz\t".repeat(1500);
    let mut times = vec![];
    for _ in 0..5 {
        send(&format!("\x1b[200~{data}\x1b[201~"));
        let t = Instant::now();
        assert!(event::poll(Duration::from_secs(3)).unwrap());
        assert!(matches!(event::read().unwrap(),Event::Paste(s) if s==data));
        times.push(t.elapsed().as_micros());
    }
    times.sort();
    report += &format!("vt,{},{}\n", data.chars().count(), times[2]);
    fs::write(path, report).unwrap();
}
