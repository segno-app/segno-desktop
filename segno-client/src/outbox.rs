//! Persistence for `segno-core`'s song-end play outbox (§9.2).
//! Chunking, retry backoff, expiry, and rejection handling live in `segno_core::plays::PlayOutbox`.

use std::path::Path;

use segno_core::plays::CompletedPlay;
use serde::{Deserialize, Deserializer, Serialize};

use crate::files::{Kept, plain};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
struct StoredPlays(#[serde(deserialize_with = "readable")] Vec<CompletedPlay>);

/// An unreadable play entry (e.g. from an older v1 file) costs only itself.
fn readable<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<CompletedPlay>, D::Error> {
    let plays = Vec::<serde_json::Value>::deserialize(from)?.into_iter();
    let read = |play| {
        serde_json::from_value::<CompletedPlay>(play)
            .inspect_err(|error| tracing::warn!(%error, "ignoring unreadable outbox play"))
    };
    Ok(plays.filter_map(|play| read(play).ok()).collect())
}

#[derive(Debug)]
pub struct PlayStore {
    kept: Kept<StoredPlays>,
}

impl PlayStore {
    pub fn open(folder: &Path, server_id: &str, user_id: &str) -> Self {
        let name = format!("plays-v2-{}-{}.json", plain(server_id), plain(user_id));
        Self { kept: Kept::open(folder.join(name)) }
    }

    pub fn load(&self) -> Vec<CompletedPlay> {
        self.kept.value.0.clone()
    }

    pub fn save(&mut self, plays: Vec<CompletedPlay>) {
        self.kept.value.0 = plays;
        self.kept.save();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use segno_core::api::Timestamp;

    use super::*;
    use crate::files::test_folder as folder;

    #[test]
    fn plays_survive_and_ignore_corrupt_entries() {
        let dir = folder("play-store");
        let play = CompletedPlay {
            play_instance_id: "pi1".into(),
            song_id: "s1".into(),
            queue_id: "q1".into(),
            played_at_wall_ms: Timestamp(1_800_000_000_000),
        };
        let mut store = PlayStore::open(&dir, "srv/1", "u1");
        store.save(vec![play.clone()]);
        assert_eq!(PlayStore::open(&dir, "srv/1", "u1").load(), vec![play.clone()]);

        let good = serde_json::to_string(&play).unwrap();
        let path = dir.join(format!("plays-v2-{}-{}.json", plain("srv/1"), plain("u1")));
        fs::write(&path, format!(r#"[{{"broken":1}},{good}]"#)).unwrap();
        assert_eq!(PlayStore::open(&dir, "srv/1", "u1").load(), vec![play]);
        let _ = fs::remove_dir_all(dir);
    }
}
