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

## Release automation

A Linux discovery job checks the latest upstream stable tag and the common patch. Only an unpublished build or a manual dispatch starts native Windows and Apple Silicon jobs. When only the launcher or Windows input changes, the Apple Silicon job may recheck and reuse the previous Mac payload after verifying its GitHub digest. Manual dispatch always builds from source. Both must pass before publication. The release tag follows fast-vX.Y.Z.N, where N comes from .github/revision. Increment it for a new build of the same upstream version. Published assets are never replaced automatically. Cache keys include platform and patch inputs. Compilation jobs have read-only repository permissions. Only the release job can publish.
