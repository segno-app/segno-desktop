//! The log of the core and the app in one file (REQ-QLT-02).

use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

use tracing_subscriber::EnvFilter;

/// A file larger than this is set aside, in place of the one before.
const LARGE: u64 = 5 * 1024 * 1024;

struct Log {
    folder: PathBuf,
    file: fs::File,
    size: u64,
    large: u64,
}

impl Log {
    fn open(folder: &Path, large: u64) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let file = fs::File::options().create(true).append(true).open(folder.join("segno.log"))?;
        let size = file.metadata()?.len();
        Ok(Self { folder: folder.into(), file, size, large })
    }

    fn start_anew(&mut self) -> io::Result<()> {
        // Also on Windows an open file can be moved: Rust opens it so.
        fs::rename(self.folder.join("segno.log"), self.folder.join("segno-before.log"))?;
        *self = Self::open(&self.folder, self.large)?;
        Ok(())
    }
}

impl Write for Log {
    /// One line at a time.
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if self.size > self.large && self.start_anew().is_err() {
            // The next try comes after as much again.
            self.size = 0;
        }
        let written = self.file.write(line)?;
        self.size += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

pub fn start(folder: &Path) {
    // Without a log the app still plays.
    let Ok(log) = Log::open(folder, LARGE) else { return };
    let filter = EnvFilter::try_from_env("SEGNO_APP_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,segno_client=debug"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(Mutex::new(log))
        .try_init();
    std::panic::set_hook(Box::new(|panic| tracing::error!(%panic, "a mistake in the core")));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_large_log_is_set_aside_while_it_runs() {
        let folder = std::env::temp_dir().join(format!("segno-log-{}", std::process::id()));
        let mut log = Log::open(&folder, 10).unwrap();
        for line in ["one, two, three\n", "four\n"] {
            log.write_all(line.as_bytes()).unwrap();
        }
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!([read("segno-before.log"), read("segno.log")], ["one, two, three\n", "four\n"]);
        fs::remove_dir_all(folder).unwrap();
    }
}
