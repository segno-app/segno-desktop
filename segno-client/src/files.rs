//! Small files that are written whole or not at all (architecture §7).

use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
};

use serde::{Serialize, de::DeserializeOwned};

/// A value in a JSON file. Without a file, or with one that cannot be read, it starts as the default.
#[derive(Debug)]
pub struct Kept<T> {
    file: PathBuf,
    pub value: T,
}

impl<T: Default + Serialize + DeserializeOwned> Kept<T> {
    /// An unreadable file is set aside, not overwritten.
    pub fn open(file: PathBuf) -> Self {
        let value = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let moved = set_aside(&file);
                tracing::warn!(?file, moved, "cannot be understood and is set aside");
                T::default()
            }),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    let moved = set_aside(&file);
                    tracing::warn!(?file, %error, moved, "cannot be read and is set aside");
                }
                T::default()
            }
        };
        Self { file, value }
    }

    pub fn save(&self) {
        let bytes = serde_json::to_vec(&self.value).unwrap_or_default();
        if let Err(error) = write_whole(&self.file, &bytes) {
            tracing::warn!(file = ?self.file, %error, "cannot be saved");
        }
    }
}

/// Under a name that is free: what was set aside before may still be needed.
fn set_aside(file: &Path) -> bool {
    let names = (1..).map(|number| if number == 1 { "broken".into() } else { format!("broken-{number}") });
    let free = names.map(|name| file.with_extension(name)).find(|name| !name.exists());
    free.is_some_and(|name| fs::rename(file, name).is_ok())
}

/// Never leaves half a file behind.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    let mut file = fs::File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(new, path)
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
    fn an_unreadable_file_is_set_aside() {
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
        Kept::<Vec<u8>>::open(file);
        assert_eq!(fs::read_to_string(folder.join("numbers.broken")).unwrap(), "[{");
        assert_eq!(fs::read_to_string(folder.join("numbers.broken-2")).unwrap(), "again");
        fs::remove_dir_all(folder).unwrap();
    }
}
