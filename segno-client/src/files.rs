//! Small files that are written whole or not at all (architecture §7).

use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use serde::{Serialize, de::DeserializeOwned};

/// A value in a JSON file. Without a file, or with one that cannot be read, it starts as the default.
#[derive(Debug)]
pub struct Kept<T> {
    file: PathBuf,
    pub value: T,
    /// The file has contents that `value` does not come from.
    unread: bool,
}

impl<T: Default + Serialize + DeserializeOwned> Kept<T> {
    pub fn open(file: PathBuf) -> Self {
        let value = match patiently(|| fs::read(&file)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::from),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
            Err(error) => Err(error),
        };
        if let Err(error) = &value {
            tracing::warn!(?file, %error, "cannot be read");
        }
        Self { file, unread: value.is_err(), value: value.unwrap_or_default() }
    }

    /// Contents that could not be read are set aside first, never overwritten.
    pub fn save(&mut self) {
        if self.unread {
            if let Err(error) = patiently(|| set_aside(&self.file)) {
                tracing::warn!(file = ?self.file, %error, "cannot be set aside, so nothing is saved");
                return;
            }
            self.unread = false;
        }
        let bytes = serde_json::to_vec(&self.value).unwrap_or_default();
        if let Err(error) = write_whole(&self.file, &bytes) {
            tracing::warn!(file = ?self.file, %error, "cannot be saved");
        }
    }
}

/// Under a name that is free: what was set aside before may still be needed.
fn set_aside(file: &Path) -> io::Result<()> {
    let names = (1..).map(|number| if number == 1 { "broken".into() } else { format!("broken-{number}") });
    let free = names.map(|name| file.with_extension(name)).find(|name| !name.exists());
    match fs::rename(file, free.ok_or(io::ErrorKind::AlreadyExists)?) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Never leaves half a file behind.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    let mut file = patiently(|| fs::File::create(&new))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    patiently(|| fs::rename(&new, path))
}

/// On Windows another program, such as a virus scanner, can hold a file for a moment. Then this tries again, for a third
/// of a second at most, because the caller waits.
fn patiently<T>(mut step: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for wait in [5, 10, 20, 40, 80, 160] {
        match step() {
            Err(error) if in_use(&error) => thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    step()
}

/// ERROR_ACCESS_DENIED (what a rename over an open file says), ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
fn in_use(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// An id as a part of a file name.
pub fn plain(id: &str) -> String {
    id.replace(|letter: char| !letter.is_ascii_alphanumeric() && letter != '-', "_")
}

/// A new, empty folder for a test.
#[cfg(test)]
pub fn test_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("segno-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_file_is_set_aside_before_the_first_save() {
        let folder = test_folder("files");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("numbers.json");
        fs::write(&file, "[{").unwrap();
        let mut numbers = Kept::<Vec<u8>>::open(file.clone());
        numbers.value.push(3);
        numbers.save();
        assert_eq!(fs::read_to_string(folder.join("numbers.broken")).unwrap(), "[{");
        assert_eq!(Kept::<Vec<u8>>::open(file.clone()).value, [3]);
        fs::write(&file, "again").unwrap();
        Kept::<Vec<u8>>::open(file).save();
        assert_eq!(fs::read_to_string(folder.join("numbers.broken")).unwrap(), "[{");
        assert_eq!(fs::read_to_string(folder.join("numbers.broken-2")).unwrap(), "again");
        let _ = fs::remove_dir_all(folder);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_in_use_for_a_moment_is_read_and_saved() {
        use std::{os::windows::fs::OpenOptionsExt as _, time::Instant};

        let folder = test_folder("in-use");
        let file = folder.join("numbers.json");
        write_whole(&file, b"[1]").unwrap();
        // As a scanner holds it: nobody else may open or replace it.
        let hold = |file: &Path| fs::OpenOptions::new().read(true).share_mode(0).open(file).unwrap();
        let hold_for_a_moment = |file: &Path| {
            let held = hold(file);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(60));
                drop(held);
            })
        };

        let moment = hold_for_a_moment(&file);
        let mut numbers = Kept::<Vec<u8>>::open(file.clone());
        moment.join().unwrap();
        assert_eq!(numbers.value, [1]);

        let moment = hold_for_a_moment(&file);
        numbers.value.push(2);
        numbers.save();
        moment.join().unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[1,2]");

        // Held while the app starts: the old contents are not read, and not lost either.
        let held = hold(&file);
        let mut numbers = Kept::<Vec<u8>>::open(file.clone());
        numbers.value.push(9);
        numbers.save();
        drop(held);
        assert_eq!(fs::read_to_string(&file).unwrap(), "[1,2]");
        numbers.save();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[9]");
        assert_eq!(fs::read_to_string(folder.join("numbers.broken")).unwrap(), "[1,2]");

        // Held for longer: it gives up soon, and what was there stays.
        let held = hold(&file);
        let start = Instant::now();
        write_whole(&file, b"[]").unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(held);
        assert_eq!(fs::read_to_string(&file).unwrap(), "[9]");
        let _ = fs::remove_dir_all(folder);
    }
}
