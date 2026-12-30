# frm-gui

**See Fightcade 2 ROM download progress on Linux.** A small GTK4 popup shows the game ID, current archive and percentage while Fightcade ROM Manager (FRM) works. It disappears 2.5 seconds after completion. If FRM reports an error, the message stays visible until you click it or a new session starts.

[![CI](https://github.com/hotline39/frm-gui/actions/workflows/ci.yml/badge.svg)](https://github.com/hotline39/frm-gui/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/hotline39/frm-gui)](https://github.com/hotline39/frm-gui/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<img src="docs/preview.png" width="360" alt="A black popup showing a sample arcade.zip download at 68 percent">

[Download for Linux](https://github.com/hotline39/frm-gui/releases/latest) · [Build from source](#build-from-source) · [Report a problem](https://github.com/hotline39/frm-gui/issues)

frm-gui runs alongside the Fightcade Flatpak. It reads the local FRM log, makes no network requests and leaves Fightcade files and settings untouched. You need a working FRM setup. This project contains no ROMs or download sources.

## Quick start

The x86-64 release was built on Fedora 45. It requires GTK 4.12 or newer and Libadwaita 1. On Fedora, install the runtime libraries with `sudo dnf install gtk4 libadwaita`. Other architectures can [build from source](#build-from-source).

```sh
base=https://github.com/hotline39/frm-gui/releases/download/v0.1.0
curl -fLO "$base/frm-gui-0.1.0-linux-x86_64.tar.gz"
curl -fLO "$base/SHA256SUMS"
sha256sum -c SHA256SUMS && tar -xzf frm-gui-0.1.0-linux-x86_64.tar.gz
cd frm-gui-0.1.0-linux-x86_64
./install.sh
~/.local/bin/frm-gui &
```

**No window at launch is expected.** Start frm-gui before joining a Fightcade channel. It skips old entries and waits for a new download or error. A second launch exits immediately. Click the popup to dismiss it. The next progress change can show it again.

### Start with Fightcade

The current source checkout adds `./install.sh --fightcade`. This option is newer than the v0.1.0 archive. Follow [Build from source](#build-from-source) and use this installer command in place of `./install.sh`.

When the Fightcade Flatpak starts, systemd starts one frm-gui process for all its instances. It stops when the last instance exits. This works from the desktop launcher and `flatpak run com.fightcade.Fightcade`. The installer replaces managed login startup entries, keeps the Niri window rule and leaves the Fightcade launcher untouched.

Requires a systemd user session where Flatpak creates numbered `app-flatpak-com.fightcade.Fightcade-*.scope` units. The installer adds a service and a scope drop-in under `~/.config/systemd/user`. Stop any manually started frm-gui process before the next Fightcade launch. Check it with `systemctl --user status frm-gui.service` while Fightcade is running.

### Start at login

Choose one installer command in the extracted folder or source checkout. Each installs the binary in `~/.local/bin`. Run it as your desktop user.

| Command | Behavior |
| --- | --- |
| `./install.sh` | Manual launch |
| `./install.sh --autostart` | XDG autostart entry for desktops such as GNOME and KDE |
| `./install.sh --niri` | Niri startup command and a floating, unfocused window at the bottom right |

The Niri option validates the updated config before replacing it. It uses `$NIRI_CONFIG` or the standard Niri config under `$XDG_CONFIG_HOME` (default `~/.config`). The installer saves backups next to existing files. On other desktops the compositor controls placement and focus. The app never requests activation.

To stop your instance, run `pkill -u "$(id -u)" -x frm-gui`. To remove the binary, managed login entries and systemd integration, run `./uninstall.sh` from the same folder. Backups remain available.

## What the popup can show

Tested against the Fightcade 2.4.2 Flatpak and FRM 0.4.3. The default log is
`~/.var/app/com.fightcade.Fightcade/data/frm.log`.
For a different installation, run `frm-gui --log /path/to/frm.log` with a compatible log.

- The Flatpak's `fcade-quark` wrapper appends terminal output using `script -a`. The parser accepts carriage returns, line feeds and records split across writes.
- The game ID comes from the FRM command line and falls back to the archive stem. Each archive has its own progress bar. A new transfer cancels the previous hide timer.
- This log omits full game titles, byte counts and speeds. The popup only displays available fields. Buffered log writes can make progress jump. Interleaved sessions share one popup and the latest parsed update wins.
- An explicit `Error:` message takes priority even when FRM exits with code zero. A nonzero exit or a session ending below 100% also triggers an error.
- Linux inotify watches the containing directory and follows log creation, deletion, truncation and replacement. GTK starts on the first visible event. There is no idle polling timer.

## Build from source

Use Rust 1.92 or newer, Cargo, a C linker, pkg-config, GTK4 and Libadwaita development files. On Fedora install the build dependencies with `sudo dnf install git gcc rust cargo pkgconf-pkg-config gtk4-devel libadwaita-devel`.

```sh
git clone https://github.com/hotline39/frm-gui.git
cd frm-gui
cargo build --release --locked
./install.sh
```

### Try it without a download

Stop any running instance first. These commands use a temporary log and leave Fightcade untouched.

```sh
log=$(mktemp)
target/release/frm-gui --log "$log" &
pid=$!
sleep 1
printf 'Downloading arcade.zip: 10%%\r' >> "$log"
sleep 1
printf 'Downloading arcade.zip: 68%%\r' >> "$log"
sleep 1
printf 'Downloading arcade.zip: 100%%\r' >> "$log"
sleep 3
kill "$pid"
rm -f "$log"
```

### Tests and performance

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
# Requires a graphical session
GSK_RENDERER=cairo cargo test --locked -- --ignored
# Requires a running Niri session, the supplied window rule and a release build
python3 tests/niri.py
# Test installer modes with temporary files and the Niri CLI
tests/launch-modes.sh
```

One local run on Fedora 45, Niri 26.04 and Wayland used a 360 × 92 logical pixel popup. The release executable was 394,880 bytes, excluding shared libraries.

| Phase | CPU, one core | RSS | PSS |
| --- | ---: | ---: | ---: |
| Before first popup, 5 s | 0.00% | 24.01 MiB | 5.85 MiB |
| Synthetic transfer, 10 s | 2.70% | 63.59 MiB | 28.87 MiB |
| After hiding, 5 s | 0.00% | 63.30 MiB | 28.73 MiB |

The test sends 1,000 synthetic redraw records per second in 100 writes. CPU is averaged over each interval from process ticks. Memory is sampled at the end. RSS includes shared pages and PSS divides those pages among processes. GTK stays initialized after the first popup. Results vary with the desktop and hardware.

## Contributing

Bug reports are welcome. Include the distro, desktop, Fightcade and FRM versions, and a short synthetic example. Keep private logs, personal paths, download links and game files out of issues and pull requests.

Independent community project. Licensed under the [MIT License](LICENSE).
