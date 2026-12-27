set -eu
label=io.github.le30r.codex-fast
domain="gui/$(id -u)"
file="$HOME/Library/LaunchAgents/$label.plist"
case "$1" in
auto-on)
  mkdir -p "$HOME/Library/LaunchAgents"
  launchctl bootout "$domain/$label" 2>/dev/null || true
  plutil -create xml1 "$file"
  plutil -insert Label -string "$label" "$file"
  plutil -insert ProgramArguments -json '[]' "$file"
  plutil -insert ProgramArguments.0 -string "$PWD/bin/codex-fast" "$file"
  plutil -insert ProgramArguments.1 -json '"--fast-auto"' "$file"
  plutil -insert StartCalendarInterval -json '{"Hour":4,"Minute":20}' "$file"
  plutil -insert ProcessType -string Background "$file"
  plutil -insert Nice -integer 15 "$file"
  plutil -insert EnvironmentVariables -json '{"PATH":"/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"}' "$file"
  launchctl bootstrap "$domain" "$file";;
auto-off)
  launchctl bootout "$domain/$label" 2>/dev/null || true
  rm -f "$file";;
esac
if launchctl print "$domain/$label" >/dev/null 2>&1; then echo "Scheduled: 04:20"; else echo "Scheduled: off"; fi
