#!/bin/bash
# Installs Brain for you only: no administrator rights, nothing outside your home folder.
#   ./install.sh            install or update
#   ./install.sh --remove   take it off again; your notes and the search index stay
set -euo pipefail
cd "$(dirname "$0")"
label=fyi.shesha.brain
bin="$HOME/.local/bin/brain"
app="$HOME/Applications/Brain.app"
agent="$HOME/Library/LaunchAgents/$label.plist"

stop() {
    launchctl bootout "gui/$(id -u)/$label" 2>/dev/null || true
    # It is gone only a moment later, and starting the new one before that fails.
    for _ in $(seq 1 50); do launchctl print "gui/$(id -u)/$label" >/dev/null 2>&1 || return 0; sleep 0.1; done
}

if [ "${1:-}" = --remove ]; then
    stop
    rm -rf "$bin" "$app" "$agent"
    echo "Removed. Your notes and the index in ~/Library/Application Support/brain are still there."
    echo "Your agents still list it. Take it out with: claude mcp remove brain, codex mcp remove brain"
    exit 0
fi

[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || { echo "This package is for Macs with Apple silicon."; exit 1; }
if xattr -p com.apple.quarantine brain >/dev/null 2>&1; then
    echo "macOS marked this download as unchecked and would refuse to start it."
    echo "If you trust it, clear the mark and run this again:"
    echo "  xattr -dr com.apple.quarantine \"$PWD\""
    exit 1
fi
if pgrep -xq brain-app; then echo "Quit Brain first."; exit 1; fi

stop
mkdir -p "$(dirname "$bin")" "$(dirname "$app")" "$(dirname "$agent")" "$HOME/Library/Logs"
# A new file and not an overwrite: agents may still be running the old one.
cp brain "$bin.new" && mv -f "$bin.new" "$bin"
rm -rf "$app" && ditto Brain.app "$app"
cat > "$agent" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array><string>$bin</string><string>serve</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ThrottleInterval</key><integer>30</integer>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/brain.log</string>
</dict></plist>
PLIST
"$bin" folders
launchctl bootstrap "gui/$(id -u)" "$agent"

cat <<DONE

Brain $("$bin" --version | cut -d' ' -f2) is installed and running. Open it from ~/Applications.

Change a folder:       $bin folders work ~/code/work
Connect Claude Code:   claude mcp add --scope user brain -- "$bin" mcp
Connect Codex:         codex mcp add brain -- "$bin" mcp
DONE
