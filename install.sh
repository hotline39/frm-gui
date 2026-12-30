#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
config=${XDG_CONFIG_HOME:-"$HOME/.config"}
binary="$HOME/.local/bin/frm-gui"
desktop="$config/autostart/frm-gui.desktop"
niri_config=${NIRI_CONFIG:-"$config/niri/config.kdl"}
mode=${1:-}
if (( $# > 1 )); then echo 'Expected at most one argument' >&2; exit 2; fi
case "$mode" in
    ""|--niri|--autostart|--uninstall) ;;
    *) echo 'Usage: ./install.sh [--niri|--autostart|--uninstall]' >&2; exit 2 ;;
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
    if grep -qFx '// BEGIN frm-gui' "$file"; then
        if ! sed -n '/^\/\/ BEGIN frm-gui$/,/^\/\/ END frm-gui$/p' "$file" | cmp -s - niri.kdl; then
            echo "Modified frm-gui block in $file. Leaving it unchanged." >&2
            return 1
        fi
        if [[ $mode != --uninstall ]]; then return 0; fi
        sed '/^\/\/ BEGIN frm-gui$/,/^\/\/ END frm-gui$/d' "$file" > "$tmp"
    elif [[ $mode == --niri ]]; then
        if [[ -s $file && -n $(tail -c 1 "$file") ]]; then printf '\n' >> "$tmp"; fi
        cat niri.kdl >> "$tmp"
    else
        return 0
    fi
    niri validate -c "$tmp"
    backup "$file"
    mv -f -- "$tmp" "$file"
)

if [[ $mode == --uninstall ]]; then
    if [[ -f $niri_config ]] && grep -qFx '// BEGIN frm-gui' "$niri_config"; then edit_niri; fi
    if [[ -f $desktop ]] && grep -qFx 'X-FRM-GUI-Managed=true' "$desktop"; then
        backup "$desktop"
        rm -- "$desktop"
    fi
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
if [[ -e $binary ]]; then backup "$binary"; fi
install -m 755 -- "$source_bin" "$binary"
case "$mode" in
    --niri) edit_niri ;;
    --autostart)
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
