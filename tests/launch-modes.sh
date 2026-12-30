#!/usr/bin/env bash
# Exercise the packaged installer without touching the active session.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
tmp=$(mktemp -d)
trap 'rm -r -- "$tmp"' EXIT
export HOME="$tmp/test user" XDG_CONFIG_HOME="$tmp/config"
export NIRI_CONFIG="$XDG_CONFIG_HOME/niri/config.kdl" NIRI_SOCKET=test
mkdir -p "$tmp/bin" "$tmp/package" "$XDG_CONFIG_HOME/niri"
printf '#!/bin/sh\nexit 0\n' > "$tmp/bin/systemctl"
chmod +x "$tmp/bin/systemctl"
export PATH="$tmp/bin:$PATH"
cp install.sh uninstall.sh niri.kdl target/release/frm-gui "$tmp/package/"
cd "$tmp/package"
printf '// user config\n' > "$NIRI_CONFIG"
units="$XDG_CONFIG_HOME/systemd/user"
service="$units/frm-gui.service"
dropin="$units/app-flatpak-com.fightcade.Fightcade-.scope.d/frm-gui.conf"
desktop="$XDG_CONFIG_HOME/autostart/frm-gui.desktop"

./install.sh --niri
grep -q '^spawn-sh-at-startup ' "$NIRI_CONFIG"
./install.sh --fightcade
./install.sh --fightcade
test "$(grep -c 'BEGIN frm-gui' "$NIRI_CONFIG")" = 1
if grep -q '^spawn-sh-at-startup ' "$NIRI_CONFIG"; then exit 1; fi
grep -q 'open-focused false' "$NIRI_CONFIG"
grep -qx 'StopWhenUnneeded=yes' "$service"
grep -qx 'Wants=frm-gui.service' "$dropin"
./install.sh --autostart
test -f "$desktop"
test ! -e "$service"
test ! -e "$dropin"
./install.sh --fightcade
test ! -e "$desktop"
./uninstall.sh
test ! -e "$service"
test ! -e "$dropin"
test ! -e "$HOME/.local/bin/frm-gui"
test "$(cat "$NIRI_CONFIG")" = '// user config'
echo 'Launch mode switching and removal passed'
