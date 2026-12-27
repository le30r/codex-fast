# codex-fast

An independent build of [OpenAI Codex CLI](https://github.com/openai/codex) for **Windows x64** and **Apple Silicon**. Run it alongside `codex`. The two commands have separate installers and update channels. They share normal Codex settings, login, history, MCP servers, skills and sandbox policy.

- **Windows paste** reads up to 1,024 console records at once on the native fallback path. The TUI processes up to 32 ready characters per iteration during an unframed paste. On compatible Herdr consoles the VT reader delivers a bracketed paste to the TUI as one event.
- **Passive diagnostics** add `/routing` and a conditional status line warning. No extra inference requests are made.
- **Updates** stage a complete release before switching the active version. Open sessions keep their original binaries.

This is a community project. OpenAI does not publish or sign these builds.

## Herdr on Windows

Version 0.180.0.4 preserves bracketed paste boundaries in compatible Herdr sessions. This speeds up long pastes and fixes a missed Enter after `hc send`. Start a new session after updating. No extra submit delay or change to paste protection is needed on the VT path.

In one Herdr Core 0.1.23 console, switching the same build from Native to VT reduced the time to the paste counter for 16,384 ASCII characters from 14.25 seconds to 3.77 ms. In a separate delivery test, the local mock API received 80/80 messages with VT and 29/80 with Native. The test used the real CLI and `hc send` with a synthetic sender.

[Paste measurements](docs/build.md#herdr-paste-on-windows) · [Submission results](docs/build.md#submission-results-for-018004) · [Regression test](tests/send-herdr.cjs)

## Install

Download the installer for your platform from [scripts](scripts) and review it first. Use a regular user account. The installer fetches the latest [release](https://github.com/le30r/codex-fast/releases), checks GitHub's SHA-256 asset digests and registers a daily update check at 04:20 local time. If no release is available yet, [build locally](docs/build.md).

**Windows** · PowerShell

```powershell
.\install.ps1
```

Open a new terminal so it picks up the user PATH.

**macOS** · Apple Silicon, Python 3 and Command Line Tools

```bash
bash install.sh
export PATH="$HOME/.local/bin:$PATH"
```

Add the export to your shell profile if needed. Use `-NoSchedule` on Windows or `--no-schedule` on macOS to skip automatic updates.

Windows binaries do not have an Authenticode signature. macOS builds use ad hoc signing and are not notarized. Keep Gatekeeper enabled. Build from source if local policy blocks a download. Checksums depend on the integrity of the GitHub account and release infrastructure.

## Use

```sh
codex-fast
codex-fast resume
codex-fast exec "Summarize this project"
```

Use the same command in Herdr. The launcher preserves the working directory, arguments, inherited environment and exit code. Local interactive sessions use Codex's embedded server to keep the official shared daemon independent. Explicit `--remote` connections still work. Set `CODEX_FAST_SHARED_DAEMON=1` to restore upstream's server selection.

| Command | Purpose |
| --- | --- |
| `codex-fast status` | Show active and previous builds, patches and schedule |
| `codex-fast update` | Check for a newer stable build and install it |
| `codex-fast rollback` | Switch back and hold the reverted release for automatic checks |
| `codex-fast doctor` | Verify executables and report available tools |
| `codex-fast bench` | Test Windows console input or time a macOS PTY paste |
| `codex-fast auto-off` / `auto-on` | Remove or register the daily check |

On Windows, set `CODEX_FAST_INPUT=native` before starting Codex to opt out of the Herdr VT exception. This leaves standard Windows Terminal negotiation unchanged. See [the paste benchmark](docs/build.md#herdr-paste-on-windows).

Only exact management commands without arguments are intercepted. Use `codex-fast --upstream doctor` to reach the original subcommand or pass a matching one-word prompt. The upstream `update` command may operate on the official installation.

## Repository layout

| Directory | Contents |
| --- | --- |
| [src](src) | Rust launcher, updater and rollback |
| [patches/common](patches/common) | Shared response diagnostics and TUI integration |
| [patches/windows](patches/windows) | Win32 console reader, VT parser and TUI event dispatch |
| [scripts](scripts) | Installers, scheduling, source builds and packaging |
| [tests](tests) | Console, TUI and PTY benchmarks |
| [.github](.github) | Release workflow and build revision |

Source checkouts, compiler output and local test data live under `.local/` and stay out of Git.

## Documentation

- [Installation paths, recovery and removal](docs/operations.md)
- [How the routing heuristic works and what it cannot establish](docs/routing.md)
- [Local builds, benchmarks and GitHub Actions](docs/build.md)

## License

[Apache-2.0](LICENSE). See [NOTICE](NOTICE) and [third-party notices](docs/THIRD_PARTY.md).
