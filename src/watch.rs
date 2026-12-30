use crate::parser::{Parser, Status};
use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, ErrorKind, Read, Seek, SeekFrom},
    os::{
        fd::{AsRawFd, RawFd},
        unix::fs::{FileExt, MetadataExt},
    },
    path::{Path, PathBuf},
};

struct Tail {
    file: File,
    offset: u64,
    // Detect truncate + rewrite even when the new length exceeds the old one
    // before the main loop gets the notification.
    suffix: Vec<u8>,
}

impl Tail {
    fn suffix_at(file: &File, offset: u64) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; offset.min(128) as usize];
        let start = offset - bytes.len() as u64;
        file.read_exact_at(&mut bytes, start)?;
        Ok(bytes)
    }
}

pub struct Monitor {
    path: PathBuf,
    notify: Inotify,
    watch: WatchDescriptor,
    name: OsString,
    tail: Option<Tail>,
    parser: Parser,
}

impl Monitor {
    pub fn new(path: PathBuf) -> io::Result<Self> {
        let notify = Inotify::init()?;
        let (watch, name) = watch_parent(&notify, &path)?;
        let mut monitor = Self {
            path,
            notify,
            watch,
            name,
            tail: None,
            parser: Parser::default(),
        };
        monitor.sync(true)?;
        Ok(monitor)
    }

    pub fn fd(&self) -> RawFd {
        self.notify.as_raw_fd()
    }

    pub fn receive(&mut self, update: impl FnOnce(Option<&Status>)) -> io::Result<()> {
        self.drain()?;
        if std::mem::take(&mut self.parser.changed) {
            update(self.parser.status.as_ref());
        }
        Ok(())
    }

    fn drain(&mut self) -> io::Result<Option<&Status>> {
        let mut buffer = [0; 8192];
        let mut changed = false;
        let mut rearm = false;
        loop {
            match self.notify.read_events(&mut buffer) {
                Ok(events) => {
                    for event in events {
                        if event.mask.contains(EventMask::Q_OVERFLOW) {
                            rearm = true;
                        } else if event.wd == self.watch {
                            if event.mask.intersects(
                                EventMask::IGNORED | EventMask::DELETE_SELF | EventMask::MOVE_SELF,
                            ) {
                                rearm = true;
                            } else if event.name == Some(self.name.as_os_str()) {
                                changed = true;
                                rearm |= event.mask.contains(EventMask::ISDIR);
                            }
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        if rearm {
            let (watch, name) = watch_parent(&self.notify, &self.path)?;
            if self.watch != watch {
                let _ = self.notify.watches().remove(self.watch.clone());
            }
            self.watch = watch;
            self.name = name;
        }
        if changed || rearm {
            self.sync(false)?;
        }
        Ok(self.parser.status.as_ref())
    }

    fn sync(&mut self, startup: bool) -> io::Result<()> {
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                self.tail = None;
                self.parser.reset();
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("Expected a regular file"));
        }
        let mut offset = 0;
        if startup {
            offset = meta.len();
        } else if let Some(tail) = &self.tail {
            let old = tail.file.metadata()?;
            if (meta.dev(), meta.ino()) == (old.dev(), old.ino())
                && meta.len() >= tail.offset
                && Tail::suffix_at(&file, tail.offset)? == tail.suffix
            {
                offset = tail.offset;
            } else {
                self.parser.reset();
            }
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut buf = [0; 16384];
        // Limit work to a snapshot even if a writer keeps appending.
        while offset < meta.len() {
            let limit = (meta.len() - offset).min(buf.len() as u64) as usize;
            let n = file.read(&mut buf[..limit])?;
            if n == 0 {
                break;
            }
            self.parser.feed(&buf[..n]);
            offset += n as u64;
        }
        let suffix = Tail::suffix_at(&file, offset)?;
        self.tail = Some(Tail {
            file,
            offset,
            suffix,
        });
        Ok(())
    }
}

// Watch the directory so atomic replacement doesn't strand us on an old inode.
// Before the first launch of Fightcade, follow the nearest existing ancestor.
fn watch_parent(notify: &Inotify, path: &Path) -> io::Result<(WatchDescriptor, OsString)> {
    let mask = WatchMask::CREATE
        | WatchMask::MOVED_TO
        | WatchMask::MOVED_FROM
        | WatchMask::DELETE
        | WatchMask::MODIFY
        | WatchMask::CLOSE_WRITE
        | WatchMask::DELETE_SELF
        | WatchMask::MOVE_SELF
        | WatchMask::ONLYDIR;
    let mut child = path;
    while let Some(parent) = child.parent() {
        match notify.watches().add(parent, mask) {
            Ok(wd) => return Ok((wd, child.file_name().unwrap().to_owned())),
            Err(e) if e.kind() == ErrorKind::NotFound => child = parent,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("No watchable parent directory"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};
    const PART: &[u8] = b"Downloading demo.zip: 17%\r";

    #[test]
    fn ignores_history_and_handles_split_appends() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("frm.log");
        fs::write(&path, b"Error: stale\n")?;
        let mut m = Monitor::new(path.clone())?;
        let mut writer = File::options().append(true).open(&path)?;
        writer.write_all(b"Downloading demo.")?;
        assert_eq!(m.drain()?, None);
        writer.write_all(b"zip: 17%\r")?;
        assert!(matches!(
            m.drain()?,
            Some(Status::Download { percent: 17, .. })
        ));
        Ok(())
    }

    #[test]
    fn create_replace_truncate_delete_recreate() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("frm.log");
        let mut m = Monitor::new(path.clone())?;
        fs::write(&path, PART)?;
        assert!(matches!(
            m.drain()?,
            Some(Status::Download { percent: 17, .. })
        ));
        let new = dir.path().join("new");
        fs::write(&new, b"Error: rotated\n")?;
        fs::rename(new, &path)?;
        assert!(matches!(m.drain()?,Some(Status::Error{reason,..}) if reason=="rotated"));
        fs::write(&path, PART)?;
        assert!(matches!(
            m.drain()?,
            Some(Status::Download { percent: 17, .. })
        ));
        fs::write(&path, b"")?;
        assert_eq!(m.drain()?, None);
        fs::write(&path, PART)?;
        fs::remove_file(&path)?;
        assert_eq!(m.drain()?, None);
        fs::write(&path, b"Downloading other.zip: 100%\r")?;
        assert!(matches!(
            m.drain()?,
            Some(Status::Download { percent: 100, .. })
        ));
        Ok(())
    }

    #[test]
    fn missing_parent_and_directory_replacement() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let data = dir.path().join("app/data");
        let path = data.join("frm.log");
        let mut m = Monitor::new(path.clone())?;
        fs::create_dir_all(&data)?;
        fs::write(&path, PART)?;
        assert!(matches!(m.drain()?, Some(Status::Download { .. })));
        fs::rename(&data, dir.path().join("old"))?;
        fs::create_dir(&data)?;
        fs::write(&path, b"Error: new folder\n")?;
        assert!(matches!(m.drain()?, Some(Status::Error { .. })));
        Ok(())
    }
}
