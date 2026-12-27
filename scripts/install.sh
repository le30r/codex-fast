#!/bin/bash
set -euo pipefail
[[ "$(uname -sm)" == "Darwin arm64" && $(id -u) != 0 ]] || exit 1
root="$HOME/.local/share/codex-fast"
mode=release
if [[ "${1:-}" == "--local" ]]; then root="$(cd "$(dirname "$0")/.." && pwd)/.local"; mode=local; shift; fi
exe="$root/bin/codex-fast"
link="$HOME/.local/bin/codex-fast"
if [[ "${1:-}" == "--uninstall" ]]; then
  "$exe" auto-off
  if [[ -L "$link" && "$(readlink "$link")" == "$exe" ]]; then rm "$link"; fi
  if [[ "$mode" == release && -f "$root/.codex-fast-install" ]]; then rm -rf "$root"; fi
  exit
fi
mkdir -p "$root/bin" "$HOME/.local/bin"
if [[ "$mode" == local ]]; then
  cargo build --manifest-path "$root/../Cargo.toml" --release --locked --target-dir "$root/launcher-target"
  cp "$root/launcher-target/release/codex-fast" "$exe"
  touch "$root/source-mode"
else
  meta="$(mktemp)"; trap 'rm -f "$meta"' EXIT
  curl -qfsSL --proto '=https' https://api.github.com/repos/le30r/codex-fast/releases/latest -o "$meta"
  python3 - "$meta" "$exe.part" <<'PY'
import sys,json,hashlib,subprocess,re
data=json.load(open(sys.argv[1]))
if not re.fullmatch(r"fast-v\d+\.\d+\.\d+\.\d+",data["tag_name"]):sys.exit("bad tag")
asset=next(x for x in data["assets"] if x["name"]=="codex-fast")
subprocess.run(["curl","-qfsSL","--proto","=https",asset["browser_download_url"],"-o",sys.argv[2]],check=True)
if "sha256:"+hashlib.sha256(open(sys.argv[2],"rb").read()).hexdigest()!=asset["digest"]:sys.exit("bad digest")
PY
  codesign --verify --strict "$exe.part"
  chmod +x "$exe.part"
  mv "$exe.part" "$exe"
  touch "$root/.codex-fast-install"
fi
"$exe" update
if [[ ! -e "$link" && ! -L "$link" ]]; then ln -s "$exe" "$link"; fi
if [[ "$(readlink "$link")" != "$exe" ]]; then echo "Existing command $link" >&2; exit 1; fi
if [[ "${1:-}" != "--no-schedule" ]]; then "$exe" auto-on; fi
"$exe" doctor
echo 'If needed add export PATH="$HOME/.local/bin:$PATH" to your shell profile.'
