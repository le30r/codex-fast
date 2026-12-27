# Operations

The standard install lives in `%LOCALAPPDATA%\Programs\codex-fast` on Windows and `~/.local/share/codex-fast` on macOS. A source install uses `.local` inside the checkout. The `bin` directory contains the launcher. Each `versions` subdirectory is a self-contained build. The first line of `active` names the active directory. The optional second line names the rollback target.

The launcher reads this small file without acquiring the updater lock. Installation, update and rollback use an exclusive lock. A failed download, incompatible patch or failed smoke test leaves the old pointer in place. Check the last file under `logs` and retry `codex-fast update`. After rollback, a manual update can reinstall the held version. Refresh the launcher itself by rerunning the installer.

If the pointer is damaged, disable the scheduled task in Task Scheduler or unload the LaunchAgent. Verify the desired executable with `--version` and `--help`. Write its directory name as the first line of `active` using ASCII or UTF-8 without a BOM. Run `codex-fast doctor` and enable the schedule again. Keep both active and rollback versions and any directories still in use by running sessions.

## Removal

Close codex-fast sessions. Use the same installer and mode that you used for installation.

| Installation | Windows | macOS |
|---|---|---|
| Release | `.\install.ps1 -Uninstall` | `bash install.sh --uninstall` |
| Source checkout | `.\scripts\install.ps1 -Local -Uninstall` | `bash scripts/install.sh --local --uninstall` |

Source checkouts remain under your control. After uninstalling, remove the generated `.local` directory if you no longer need its cache or diagnostics. Remove any PATH export you added specifically for this command and the optional [routing cache](routing.md). The uninstaller leaves CODEX_HOME, the official client and shared developer tools intact.
