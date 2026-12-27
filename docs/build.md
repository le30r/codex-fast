# Building and testing

Install Git, curl, CMake and rustup. Use MSVC Build Tools with the Windows SDK on Windows or Xcode Command Line Tools, Python 3 and PowerShell 7 on macOS. Select a current Rust stable toolchain for the launcher. The source builder reads the Codex compiler version from the selected tag.

```powershell
.\scripts\install.ps1 -Local
```

```bash
bash scripts/install.sh --local
```

Local installs use the source channel. Official stable tags are discovered through GitHub Releases. The builder checks out the matching tag, verifies the V8 artifact against the checksum manifest in that tag, checks the lockfile diff for workspace version changes and builds in release mode. Windows input patches apply to a separate copy of the exact crossterm revision. The common patch installs the observer and TUI hooks. A known equivalent implementation is skipped. Unknown patch contexts fail closed for manual review.

Allow at least 18 GiB of free space for a cold build. The target cache can grow with successive versions. The initial local build uses four Cargo jobs and automatic builds use two. Rust's largest compilation units still require substantial memory. Windows checks available RAM and disk before local compilation. Disable automatic checks when using a memory-intensive workload.

## Validation

- `cargo test --locked` exercises the version parser and routing transitions.
- On Windows, `codex-fast bench` compares the original and modified crossterm with real Win32 input records and checks every character and selected hotkeys. The timing excludes injection. It measures input handling rather than UI latency.
- `tests/screen.rs` measures Win32 injection to the exact large-paste placeholder in a separate test terminal. Compile with rustc and pass the absolute CLI path, output path and mode (private for a private console, external for a dedicated terminal). Never run it in a shared console.
- On Mac, `tests/bench-vt` measures a bracketed paste to the Codex placeholder inside a PTY with an isolated fake provider. It does not measure a specific terminal emulator or network response.

## Herdr paste on Windows

Codex enables bracketed paste and asks the terminal for modes 2004 and 9001. Windows Terminal answered `1,1` on the test machine. Herdr Core 0.1.23 answered `1,0`. Its [relay](https://github.com/herdrdev/herdr-core/blob/v0.1.23/crates/herdr-core/src/relay.rs) tracks Win32 input separately from the screen that answers mode queries. In Native mode ConPTY stripped the frame and expanded 16,384 ASCII characters into 16,384 presses and 16,384 releases.

The exception requires a nonempty `HC_TERMINAL_ID`, `TERM_PROGRAM=ghostty`, active paste (2004 set or permanently set) and an explicit unknown 9001 reply. Codex requests Win32 reporting before enabling VT input to retain Shift+Enter. On handoff it uses the existing restoration code, treating unreported 9001 as initially disabled. Missing replies, failed negotiation or a failed console mode switch leave native input in place. The normal 9001 set/reset replies keep their upstream meaning. Set `CODEX_FAST_INPUT=native` to disable the exception.

Run from Herdr with Node.js and Rust installed. Pass the direct CLI binary so the test owns its lifetime. Each invocation starts an isolated 128 × 42 terminal on the same core, uses a temporary Codex home and a loopback provider, and checks the actual console mode.

```powershell
$cli = ".local\versions\0.180.0.4\codex.exe"
node tests/bench-herdr.cjs $cli native 5
node tests/bench-herdr.cjs $cli auto 5
```

Timing starts when the attached viewer writes the complete bracketed frame to `hc connect`. It ends when the returning terminal output contains the expected large-paste counter. The test exercises Herdr Core, ConPTY, crossterm and Codex rendering. It excludes the OS clipboard and desktop compositor. Both modes use identical bytes. The mixed sample contains ASCII, Cyrillic, CJK, emoji, Tab and CR. Starting with two ASCII letters avoids the native composer's separate treatment of an initial IME commit.

With a numeric sample count the test uses `--no-alt-screen` to match the older screen probe. Replace the count with `default` for one 16,384-character ASCII paste with normal screen selection. Native input can take many seconds on that screen.

### Local measurements for 0.180.0.4

Windows x64, Herdr Core 0.1.23, a 128 × 42 viewer, no concurrent builds. Times in milliseconds from the same viewer implementation. The inline results for 16,384 characters are medians of five pastes per cell. Other cells are single observations.

| Screen and input | .3 Native | .4 Native | .4 auto (VT) |
| --- | ---: | ---: | ---: |
| Default, 16,384 ASCII | 15,073.36 | 12,707.25 | 4.10 |
| Inline, 2,048 ASCII | 281.80 | 220.82 | 1.39 |
| Inline, 8,192 ASCII | 857.42 | 716.58 | 2.13 |
| Inline, 16,384 ASCII | 1,685.32 | 1,524.73 | 2.55 |
| Inline, 16,384 mixed | 1,482.05 | 1,442.72 | 21.83 |

A separate run reused one ConPTY for both .4 modes with the default screen. The input console mode changed from 152 to 664 and latency fell from 14,246.63 to 3.77 ms. The two inline modes were 496 and 1008. In both pairs the only changed flag was `ENABLE_VIRTUAL_TERMINAL_INPUT`. Inline VT took 10.41, 34.13 and 140.46 ms for 65,536, 262,144 and 1,048,576 ASCII characters respectively. A mixed paste starting with non-ASCII text also produced one exact 16,384-character counter in VT. The native heuristic can display the first characters separately.

In a temporary instrumented build, Native expanded the default-screen paste into 32,768 TUI key deliveries. Of 13.80 s elapsed, 12.58 s was in the application event handler, including 0.29 s in the key handler and 0.076 s in the composer key handler. Console mode checks took a further 0.64 s. The paste integration and final render took under 1 ms combined. On the inline screen, the original 32-event loop never took a second character because of intervening releases. Accepting releases into the loop preserved all dispatches and took 1.37 s compared with 1.31 s originally, so that experiment was discarded.

VT kept the delimiters, returned one paste event and avoided the 60 ms native burst timeout. With the original scheduler the inline VT sample took 15.65–16.75 ms across eight runs. The new scheduler skips an already expired sleep after a composer paste and still clamps draws to 120 FPS. The final five-run range was 2.37–3.46 ms.

The host test also compared decoded text across fragmented frames, Unicode, paired whitespace reports and serialized input. A lone Escape worked on a fresh connection, and Win32 Escape worked in report mode. Switching from Win32 key reports to a bare Escape within one connection could leave the byte pending before `ReadConsoleInputW` in both modes. Keep the keyboard transport consistent.

### Herdr message submission on Windows

Run the regression check from the repository root with Node.js, Rust, Git for Windows and Herdr Core 0.1.23 installed. Use direct Codex binaries. The single-binary check exercises automatic VT selection at 0 ms and the Core default (200 ms), twice each.

```powershell
$cli = ".local\versions\0.180.0.4\codex.exe"
node tests/send-herdr.cjs $cli

# Include controls, two rounds per input mode and gap
$official = "$env:LOCALAPPDATA\Programs\OpenAI\Codex\bin\codex.exe"
$previous = "$env:LOCALAPPDATA\Programs\codex-fast\versions\0.180.0.3\codex.exe"
node tests/send-herdr.cjs $official $previous $cli 2 "0,50,150,200" "official,prev,native,auto"
```

The test creates a private `HC_SESSION` with its own Core state and templates under `.local/send-*`. A Node sender reports OSC 7501 status so Core includes its normal sender tag. Each client and gap gets a fresh 100 × 30 ConPTY, an empty working directory and a temporary Codex home. The driver checks the actual console mode. The 200 ms case uses plain `hc run`. Other cases use Core's `terminal.run` with a template specifying `paste_gap_ms` and a child PATH including Git's `sh.exe`. Every scored submission uses the real `hc send`. The gap is between the paste and the submit key inside Core.

Each round includes short ASCII, Cyrillic, mixed Unicode, multiline text, three successive messages, a request with an open response stream, a follow-up during that stream and a 16,384-character payload. The loopback Responses handler checks the latest user message including the Core tag, order and request count. Title generation is excluded. A follow-up may interrupt the stream or drain after it finishes. Timing in `results.log` runs from starting the send command to receiving the request, in milliseconds. It includes Core's startup checks and submit gap.

A miss fails the test. For controls only, a separate Enter in the isolated idle terminal checks the draft before proceeding. A `rescued` row is always a failure. The comparison command therefore exits nonzero when it reproduces the Native bug. A row marked `ok` requires the exact request without intervention.

Native input loses bracketed paste boundaries. Codex can then append Enter as a newline to an active burst or within the 120 ms suppression window after recent keys. With a long input, processing the backlog can outlast the entire send gap. VT preserves the explicit paste event. The composer clears its burst window before the following Enter. No global setting changes are required.

For orchestration, distinguish delivery from Core's `started` flag. An already working terminal can report `started:true` even if the new message stays in the draft. Check for an acknowledgement specific to the message before retrying. Core can also reject a send during startup with `unavailable` and an explicit indication that nothing was typed. Wait for readiness before retrying that case.

#### Submission results for 0.180.0.4

I used Herdr Core 0.1.23 on Windows x64 for all 320 trials. Each cell gives the number of exact deliveries in two rounds of ten. Parentheses show each round separately. The official executable on this system was 0.179.0. The last two rows isolate input mode in the **same 0.180.0.4 executable**, with console modes 152 and 664. Separate Core sessions used the same geometry and synthetic workload. These are local results and may vary with scheduling.

| Client | 0 ms | 50 ms | 150 ms | 200 ms (default) | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| Official 0.179.0 | 0 (0+0) | 0 (0+0) | 9 (6+3) | 18 (9+9) | 27/80 |
| 0.180.0.3 | 0 (0+0) | 0 (0+0) | 16 (8+8) | 18 (9+9) | 34/80 |
| 0.180.0.4 Native | 0 (0+0) | 0 (0+0) | 11 (6+5) | 18 (9+9) | 29/80 |
| 0.180.0.4 automatic VT | 20 (10+10) | 20 (10+10) | 20 (10+10) | 20 (10+10) | 80/80 |

All three Native configurations missed both 16,384-character messages even at 200 ms. Across all four gaps, each delivered 0/8 long messages unaided, versus 8/8 with VT. In a separate Native control, I sent two distinct messages with zero gap, verified that neither produced a request, then pressed Enter once. The server received both tagged messages in **one** request separated by a literal newline. This explains why resending the whole prompt on a timeout can duplicate text.

The 80 VT deliveries above and 89 additional VT checks gave **169 successful deliveries**. The supplementary checks used the same local handler. The single-binary regression command above repeats the first group. To reproduce the other controls, use fresh terminals and the same sender and request checks as [the harness](../tests/send-herdr.cjs).

| Additional VT check | How it was run | Delivered |
| --- | --- | ---: |
| Regression repeat | Two rounds each at 0 and 200 ms | 40/40 |
| Back-to-back sends | 0 ms, start each call when the last command returns, without waiting for idle | 16/16 |
| During generation | Three follow-ups per gap at 0 and 200 ms, keep the first SSE response open until after observing the follow-up | 6/6 |
| Waiting sender | Six calls per gap at 0 and 200 ms with `hc send --wait`, add `--if idle` when idle | 12/12 |
| Short payloads | Five calls per gap at 100, 120 and 130 ms. Native delivered 0/15 in this control | 15/15 |

The 169 count includes the VT row of the main table. It excludes stream setup requests and diagnostic retries. The sender was a Node fixture running the installed `hc` command, and the recipient was a real Codex TUI using a loopback mock. No OpenCode session or live OpenAI inference was involved. These checks cover message submission through Core. They do not measure model behavior or guarantee exactly-once delivery.

Core can reject a send before writing anything while a new terminal is still producing output. One early stream setup probe hit this guard. I repeated that control after startup. The table counts sends in ready sessions. See [Core's send and startup logic](https://github.com/herdrdev/herdr-core/blob/d21484342a1431b018f41e753b328ad049983649/crates/herdr-core/src/input.rs#L492-L575), [Codex paste handling](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/tui/src/bottom_pane/chat_composer/paste_input.rs) and [the burst detector](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/tui/src/bottom_pane/paste_burst.rs).

## Release automation

A Linux discovery job checks the latest upstream stable tag and the common patch. Only an unpublished build or a manual dispatch starts native Windows and Apple Silicon jobs. When only the launcher or Windows input changes, the Apple Silicon job may recheck and reuse the previous Mac payload after verifying its GitHub digest. Manual dispatch always builds from source. Both must pass before publication. The release tag follows fast-vX.Y.Z.N, where N comes from .github/revision. Increment it for a new build of the same upstream version. Published assets are never replaced automatically. Cache keys include platform and patch inputs. Compilation jobs have read-only repository permissions. Only the release job can publish.
