#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
config=${XDG_CONFIG_HOME:-"$HOME/.config"}
binary="$HOME/.local/bin/frm-gui"
desktop="$config/autostart/frm-gui.desktop"
niri_config=${NIRI_CONFIG:-"$config/niri/config.kdl"}
units="$config/systemd/user"
service="$units/frm-gui.service"
dropin="$units/app-flatpak-com.fightcade.Fightcade-.scope.d/frm-gui.conf"
mode=${1:-}
if (( $# > 1 )); then echo 'Expected at most one argument' >&2; exit 2; fi
case "$mode" in
    ""|--niri|--autostart|--fightcade|--uninstall) ;;
    *) echo 'Usage: ./install.sh [--niri|--autostart|--fightcade|--uninstall]' >&2; exit 2 ;;
esac

backup() {
    local dst
    dst=$(mktemp "$1.frm-gui-backup.XXXXXXXX")
    cp -p -- "$1" "$dst"
    echo "Backup saved to $dst"
}

edit_niri() (
    local file tmp
    file=$(realpath -e -- "$niri_config")
    tmp=$(mktemp --suffix=.kdl "$(dirname -- "$file")/.frm-gui.XXXXXXXX")
    trap 'rm -f -- "$tmp"' EXIT
    cp -p -- "$file" "$tmp"
    local begin='// BEGIN frm-gui'
    if grep -qFx "$begin" "$file"; then
        local block
        block=$(sed -n '/^\/\/ BEGIN frm-gui$/,/^\/\/ END frm-gui$/p' "$file")
        if [[ $block != "$(cat niri.kdl)" && $block != "$(window_rule)" ]]; then
            echo "Modified frm-gui block in $file. Leaving it unchanged." >&2
            return 1
        fi
        sed '/^\/\/ BEGIN frm-gui$/,/^\/\/ END frm-gui$/d' "$file" > "$tmp"
    fi
    if [[ $mode != --uninstall ]]; then
        if [[ -s $tmp && -n $(tail -c 1 "$tmp") ]]; then printf '\n' >> "$tmp"; fi
        if [[ $mode == --niri ]]; then cat niri.kdl >> "$tmp"
        else window_rule >> "$tmp"
        fi
    fi
    if cmp -s "$file" "$tmp"; then return 0; fi
    niri validate -c "$tmp"
    backup "$file"
    mv -f -- "$tmp" "$file"
)

window_rule() {
    sed '/^spawn-sh-at-startup /d' niri.kdl
}

remove_login_entry() {
    if [[ -f $desktop ]] && grep -qFx 'X-FRM-GUI-Managed=true' "$desktop"; then
        backup "$desktop"
        rm -- "$desktop"
    fi
}

managed_unit() {
    [[ -f $1 && ! -L $1 ]] && grep -qFx '# Managed by frm-gui' "$1"
}

remove_fightcade_units() {
    local changed=false
    for file in "$dropin" "$service"; do
        if managed_unit "$file"; then
            backup "$file"
            if [[ $file == "$service" ]]; then systemctl --user stop frm-gui.service; fi
            rm -- "$file"
            changed=true
        fi
    done
    if [[ $changed == true ]]; then systemctl --user daemon-reload; fi
}

install_fightcade_units() {
    mkdir -p -- "$(dirname -- "$dropin")"
    for file in "$dropin" "$service"; do
        if [[ -e $file || -L $file ]]; then
            if ! managed_unit "$file"; then
                echo "Refusing to replace unmanaged file $file" >&2
                return 1
            fi
            backup "$file"
        fi
    done
    cat > "$service" <<'UNIT'
# Managed by frm-gui
[Unit]
Description=Fightcade ROM Manager progress
StopWhenUnneeded=yes

[Service]
ExecStart=%h/.local/bin/frm-gui
UNIT
    # Flatpak creates a numbered scope per instance. A weak dependency keeps
    # Fightcade independent of monitor startup and shares one service.
    cat > "$dropin" <<'UNIT'
# Managed by frm-gui
[Unit]
Wants=frm-gui.service
UNIT
    systemctl --user daemon-reload
}

has_niri_block() {
    [[ -f $niri_config ]] && grep -qFx '// BEGIN frm-gui' "$niri_config"
}

if [[ $mode == --uninstall ]]; then
    if has_niri_block; then edit_niri; fi
    remove_login_entry
    remove_fightcade_units
    rm -f -- "$binary"
    echo 'Removed frm-gui. An existing process will stop at logout.'
    exit 0
fi

if [[ -f Cargo.toml ]]; then
    cargo build --locked --release
    source_bin="${CARGO_TARGET_DIR:-target}/release/frm-gui"
else
    source_bin=./frm-gui
fi
"$source_bin" --version
mkdir -p -- "$(dirname -- "$binary")"
if [[ ! -x $binary ]] || ! cmp -s "$source_bin" "$binary"; then
    if [[ -e $binary ]]; then backup "$binary"; fi
    install -m 755 -- "$source_bin" "$binary"
fi
case "$mode" in
    --fightcade)
        systemctl --user show-environment >/dev/null
        install_fightcade_units
        if has_niri_block || [[ -n ${NIRI_SOCKET:-} && -f $niri_config ]]; then edit_niri; fi
        remove_login_entry
        ;;
    --niri)
        edit_niri
        remove_login_entry
        remove_fightcade_units
        ;;
    --autostart)
        if has_niri_block; then edit_niri; fi
        remove_fightcade_units
        mkdir -p -- "$(dirname -- "$desktop")"
        if [[ -e $desktop ]]; then backup "$desktop"; fi
        if [[ -L $desktop ]]; then echo 'Refusing to overwrite a symlink' >&2; exit 1; fi
        cat > "$desktop" <<'ENTRY'
[Desktop Entry]
Type=Application
Name=frm-gui
Comment=Show Fightcade ROM Manager download progress
Exec=sh -c "exec \\"\\$HOME/.local/bin/frm-gui\\""
Terminal=false
X-FRM-GUI-Managed=true
ENTRY
        ;;
esac
echo "Installed $binary"
