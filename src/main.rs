mod parser;
mod ui;
mod watch;

use gtk::glib;
use std::{
    env, io,
    os::linux::net::SocketAddrExt,
    os::unix::net::{SocketAddr, UnixListener},
};
use watch::Monitor;

fn main() -> io::Result<()> {
    // A small 2D window needs no GPU context. Respect explicit user choices.
    if env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: still single-threaded, before GLib or GTK initialization.
        unsafe { env::set_var("GSK_RENDERER", "cairo") };
    }
    let mut args = env::args_os().skip(1);
    let path = match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("--help" | "-h") => {
            println!(
                "Usage: frm-gui [--log PATH]\nWatch new Fightcade ROM Manager messages. Only one instance runs per user."
            );
            return Ok(());
        }
        Some("--version" | "-V") => {
            println!("frm-gui {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--log") if args.len() == 1 => env::current_dir()?.join(args.next().unwrap()),
        None if env::args_os().len() == 1 => {
            glib::home_dir().join(".var/app/com.fightcade.Fightcade/data/frm.log")
        }
        _ => return Err(io::Error::other("Usage: frm-gui [--log PATH]")),
    };
    // Linux abstract sockets disappear automatically, even after a crash.
    let name = format!("frm-gui.{}", glib::user_name().to_string_lossy());
    let addr = SocketAddr::from_abstract_name(name.as_bytes())?;
    let _instance = UnixListener::bind_addr(&addr).map_err(|e| {
        if e.kind() == io::ErrorKind::AddrInUse {
            io::Error::other("frm-gui is already running")
        } else {
            e
        }
    })?;
    glib::set_program_name(Some("frm-gui"));
    let mut monitor = Monitor::new(path)?;
    let mut popup = ui::Popup::default();
    glib_unix::unix_fd_add_local(monitor.fd(), glib::IOCondition::IN, move |_, _| {
        if let Err(e) = monitor.receive(|status| popup.update(status)) {
            eprintln!("frm-gui: cannot read log: {e}");
        }
        glib::ControlFlow::Continue
    });
    glib::MainLoop::new(None, false).run();
    Ok(())
}
