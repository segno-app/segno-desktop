//! Covers as files on this computer (REQ-BRW-11; §6.5).

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use tokio::sync::Semaphore;

use crate::{
    api::Cover,
    files::plain,
    http::{Error, Http},
};

/// About three times what 2,000 albums take in the sizes the pages use.
const LIMIT: u64 = 500 * 1024 * 1024;
/// Nothing takes so long to save.
const LEFT_OVER: Duration = Duration::from_secs(60);
const AT_ONCE: usize = 8;
/// A file read again is marked as used when its mark is older than this.
const FRESH: Duration = Duration::from_secs(24 * 3600);

/// The sizes Segno offers, and the version of its drawing.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Renditions {
    #[serde(default)]
    pub sizes: Vec<u32>,
    #[serde(default)]
    pub version: String,
}

impl Renditions {
    /// The smallest one at least `pixels` wide, else the largest. `None`: Segno has only the original.
    pub fn size_for(&self, pixels: u32) -> Option<u32> {
        self.sizes.iter().filter(|size| **size >= pixels).min().or(self.sizes.iter().max()).copied()
    }
}

#[derive(Debug)]
pub struct Covers {
    folder: PathBuf,
    gate: Semaphore,
}

impl Covers {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, gate: Semaphore::new(AT_ONCE) }
    }

    /// Removes what was not used for the longest time. Only at the start, so no file goes while a page needs it.
    pub fn clean(&self) {
        if let Err(error) = clean(&self.folder, LIMIT)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "the covers cannot be cleaned up");
        }
    }

    /// The file with this cover, at least `pixels` wide when Segno has it so large. With `again` a new copy.
    pub async fn file(
        &self,
        http: &Http,
        renditions: &Renditions,
        cover: &Cover,
        pixels: u32,
        again: bool,
    ) -> Result<PathBuf, Error> {
        let (size, version) = match renditions.size_for(pixels) {
            Some(size) => (size.to_string(), renditions.version.as_str()),
            None => ("original".into(), ""),
        };
        let file = self.folder.join(format!("{}-{size}-{}", plain(&cover.id), plain(version)));
        if !again && is_there(&file) {
            return Ok(file);
        }
        // Closed gates cannot happen, and an open one is no reason to fail.
        let _turn = self.gate.acquire().await;
        if !again && is_there(&file) {
            return Ok(file);
        }
        let bytes = http
            .bytes(&format!(
                "covers/{}?size={size}&v={}",
                crate::http::segment(&cover.id),
                crate::http::segment(version)
            ))
            .await?;
        let (folder, target) = (self.folder.clone(), file.clone());
        let written = tokio::task::spawn_blocking(move || {
            fs::create_dir_all(&folder)?;
            let new = folder.join(format!("{}.new", uuid::Uuid::new_v4()));
            fs::write(&new, &bytes)?;
            fs::rename(new, target)
        });
        match written.await {
            Ok(Ok(())) => Ok(file),
            Ok(Err(error)) => Err(Error::Unexpected(format!("a cover cannot be saved: {}", error.kind()))),
            Err(_) => Err(Error::Unexpected("a cover cannot be saved".into())),
        }
    }
}

/// Also marks it as used.
fn is_there(file: &Path) -> bool {
    let Ok(data) = fs::metadata(file) else { return false };
    let age = data.modified().ok().and_then(|time| time.elapsed().ok()).unwrap_or_default();
    if age > FRESH {
        let marked =
            fs::File::options().append(true).open(file).and_then(|file| file.set_modified(SystemTime::now()));
        if marked.is_err() {
            tracing::warn!("a cover cannot be marked as used");
        }
    }
    data.len() > 0
}

fn remove(file: &Path) -> io::Result<()> {
    fs::remove_file(file)
        .or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
}

fn clean(folder: &Path, limit: u64) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        // One that was being saved has its real name by now.
        let Ok(data) = entry.metadata() else { continue };
        if entry.path().extension().is_some_and(|end| end == "new") {
            // Left over from a run that ended in the middle. A young one is being saved at this moment.
            if data.modified()?.elapsed().is_ok_and(|age| age > LEFT_OVER) {
                remove(&entry.path())?;
            }
        } else if data.is_file() {
            files.push((data.modified()?, data.len(), entry.path()));
        }
    }
    let mut size = files.iter().map(|(_, size, _)| size).sum::<u64>();
    files.sort();
    for (_, bytes, file) in files {
        if size <= limit {
            break;
        }
        remove(&file)?;
        size -= bytes;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::test_folder;

    #[test]
    fn the_least_used_go_first() {
        let folder = test_folder("covers-clean");
        fs::create_dir_all(&folder).unwrap();
        let file = |name: &str, days: u64| {
            fs::write(folder.join(name), [0; 10]).unwrap();
            let time = SystemTime::now() - Duration::from_secs(days * 24 * 3600);
            fs::File::options()
                .append(true)
                .open(folder.join(name))
                .and_then(|file| file.set_modified(time))
                .unwrap();
        };
        file("old", 9);
        file("older-but-used", 20);
        file("new", 0);
        file("half.new", 1);
        file("now.new", 0);
        assert!(is_there(&folder.join("older-but-used")));
        clean(&folder, 20).unwrap();
        let mut left: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["new", "now.new", "older-but-used"]);
        let _ = fs::remove_dir_all(folder);
    }
}
