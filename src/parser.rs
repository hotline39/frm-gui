//! FRM 0.4.3 output, wrapped by util-linux script(1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Download {
        game: String,
        file: String,
        percent: u8,
    },
    Error {
        game: Option<String>,
        reason: String,
    },
}

#[derive(Default)]
pub struct Parser {
    game: Option<String>,
    pub status: Option<Status>,
    pub changed: bool,
    line: Vec<u8>,
    overflow: bool,
}

impl Parser {
    pub fn reset(&mut self) {
        *self = Self {
            changed: self.status.is_some(),
            ..Self::default()
        };
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            match byte {
                b'\r' | b'\n' => {
                    if !self.overflow && !self.line.is_empty() {
                        let line = std::mem::take(&mut self.line);
                        if let Ok(text) = std::str::from_utf8(&line) {
                            self.record(text.trim());
                        }
                        self.line = line;
                    }
                    self.line.clear();
                    self.overflow = false;
                }
                _ if self.line.len() < 8192 => self.line.push(byte),
                _ => self.overflow = true,
            }
        }
    }

    fn record(&mut self, line: &str) {
        if line.starts_with("Script started on ") {
            self.game = line
                .split_once("/frm ")
                .and_then(|(_, args)| args.split('"').next()?.split_whitespace().nth(1))
                .map(str::to_owned);
            self.changed |= self.status.take().is_some();
        } else if let Some(reason) = line.strip_prefix("Error:") {
            self.error(reason.trim());
        } else if line.starts_with("Script done on ") {
            // FRM can print an explicit error and still exit with code 0.
            if !matches!(self.status, Some(Status::Error { .. })) {
                if let Some(code) = line
                    .split_once("COMMAND_EXIT_CODE=\"")
                    .and_then(|(_, rest)| rest.split_once('"')?.0.parse::<i32>().ok())
                    && code != 0
                {
                    self.error(&format!("FRM exited with code {code}"));
                } else if matches!(
                    self.status,
                    Some(Status::Download {
                        percent: 0..=99,
                        ..
                    })
                ) {
                    self.error("FRM ended before 100%");
                }
            }
            self.game = None;
        } else if let Some((file, percent)) = progress(line) {
            let game = self
                .game
                .as_deref()
                .unwrap_or_else(|| file.strip_suffix(".zip").unwrap_or(file));
            if let Some(Status::Download {
                file: prev,
                percent: value,
                ..
            }) = &mut self.status
                && prev == file
            {
                self.changed |= *value != percent;
                *value = percent;
                return;
            }
            self.changed = true;
            self.status = Some(Status::Download {
                game: game.into(),
                file: file.into(),
                percent,
            });
        }
    }

    fn error(&mut self, reason: &str) {
        self.changed = true;
        self.status = Some(Status::Error {
            game: self.game.clone(),
            reason: if reason.is_empty() {
                "FRM error"
            } else {
                reason
            }
            .into(),
        });
    }
}

fn progress(line: &str) -> Option<(&str, u8)> {
    let (file, value) = line.strip_prefix("Downloading ")?.rsplit_once(": ")?;
    let (value, _) = value.split_once('%')?;
    let percent = value.parse().ok()?;
    (!file.is_empty() && percent <= 100).then_some((file, percent))
}

#[cfg(test)]
mod tests {
    use super::*;
    const START: &[u8] = b"Script started on DATE [COMMAND=\"/app/fightcade/Fightcade/emulator/frm fbneo demo\" <not executed on terminal>]\n";
    const DONE: &[u8] = b"Script done on DATE [COMMAND_EXIT_CODE=\"0\"]\n";

    #[test]
    fn handles_terminal_redraws_and_chunk_boundaries() {
        let mut p = Parser::default();
        p.feed(START);
        p.feed(b"  Searching for required roms...\r\n  Downloading demo.zip: 0% [ ]\r  Downloading demo.zip: 4");
        assert!(matches!(
            p.status,
            Some(Status::Download { percent: 0, .. })
        ));
        p.feed(b"2% [..  ]\r\r\n");
        assert_eq!(
            p.status,
            Some(Status::Download {
                game: "demo".into(),
                file: "demo.zip".into(),
                percent: 42
            })
        );
    }

    #[test]
    fn multiple_archives_then_another_session() {
        let mut p = Parser::default();
        p.feed(START);
        p.feed(b"Downloading demo.zip: 100% [.]\rDownloading parent.zip: 2% [ ]\r");
        assert_eq!(
            p.status,
            Some(Status::Download {
                game: "demo".into(),
                file: "parent.zip".into(),
                percent: 2
            })
        );
        p.feed(b"Downloading parent.zip: 100% [.]\r");
        p.feed(DONE);
        assert!(matches!(
            p.status,
            Some(Status::Download { percent: 100, .. })
        ));
        p.feed(
            b"Script started on DATE [COMMAND=\"/bin/frm fbneo next\"]\nDownloading next.zip: 1%\r",
        );
        assert!(matches!(p.status, Some(Status::Download {ref game,percent:1,..}) if game=="next"));
    }

    #[test]
    fn explicit_error_survives_zero_exit_and_can_recover() {
        let mut p = Parser::default();
        p.feed(START);
        p.feed(b"  Error: Missing file [example.json]\r\n");
        p.feed(DONE);
        assert_eq!(
            p.status,
            Some(Status::Error {
                game: Some("demo".into()),
                reason: "Missing file [example.json]".into()
            })
        );
        p.feed(START);
        p.feed(b"Downloading demo.zip: 3%\rError: interrupted\n");
        assert!(matches!(p.status,Some(Status::Error {ref reason,..}) if reason=="interrupted"));
        p.feed(START);
        p.feed(DONE);
        assert_eq!(p.status, None);
    }

    #[test]
    fn interrupted_or_nonzero_exit_is_not_success() {
        let mut p = Parser::default();
        p.feed(b"Downloading test.zip: 99%\r");
        p.feed(DONE);
        assert!(matches!(p.status, Some(Status::Error { .. })));
        p.feed(START);
        p.feed(b"Script done on DATE [COMMAND_EXIT_CODE=\"7\"]\n");
        assert!(matches!(p.status,Some(Status::Error {ref reason,..}) if reason.contains('7')));
    }

    #[test]
    fn distinguishes_another_download_from_duplicate_redraws() {
        let mut p = Parser::default();
        let done = b"Downloading demo.zip: 100%\r";
        p.feed(done);
        p.changed = false;
        p.feed(done);
        assert!(!p.changed);
        p.feed(b"Downloading demo.zip: 0%\r");
        p.feed(done);
        assert!(p.changed);
    }

    #[test]
    fn ignores_noise_and_bounds_incomplete_records() {
        let mut p = Parser::default();
        p.feed(&[b'x'; 9000]);
        p.feed(b"Downloading test.zip: 42%\rDownloading test.zip: 101%\n\xff\n");
        assert_eq!(p.status, None);
        p.feed(b"Downloading test.zip: 80%\r");
        assert!(matches!(p.status,Some(Status::Download {ref game,..}) if game=="test"));
    }
}
