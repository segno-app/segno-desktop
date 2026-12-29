//! Maps desktop `Press` actions into `segno_core::api::LiveCommand`s.

use segno_core::api::{InsertAt, LiveCommand};

use crate::{
    api::Queue,
    machine::{
        edit::{Edit, Place, Songs},
        lane::{Load, Notice, Press},
    },
};

/// Translates a desktop `Press` into a Connect v2 `LiveCommand`.
/// Returns `Ok(None)` for `Press::PauseHere` (handled locally via `Event::PauseHere`),
/// or `Err(Notice::QueueChanged)` if an index/song edit cannot be matched to the current queue entries.
pub(crate) fn to_live_command(press: &Press, queue: Option<&Queue>) -> Result<Option<LiveCommand>, Notice> {
    let cmd = match press {
        Press::Play => LiveCommand::play(false),
        Press::PlayHere => LiveCommand::play(true),
        Press::Pause => LiveCommand::Pause,
        Press::PauseHere => return Ok(None),
        Press::Next => LiveCommand::Next,
        Press::Previous => LiveCommand::Previous,
        Press::Seek { position_ms } => LiveCommand::Seek { position_ms: *position_ms },
        Press::Jump { index, song_id } => {
            let entry_id = match queue {
                Some(q) => Some(
                    q.entries
                        .get(*index)
                        .filter(|e| e.song_id == *song_id)
                        .ok_or(Notice::QueueChanged)?
                        .entry_id
                        .clone(),
                ),
                None => None,
            };
            LiveCommand::Jump {
                entry_id,
                song_id: Some(song_id.clone()),
                index: Some(*index),
                position_ms: None,
                target_here: false,
                target: None,
            }
        }
        Press::Load { what, index, position_ms } => match what {
            Load::Album(id) => LiveCommand::load_album(id.clone(), Some(*index), Some(*position_ms), false),
            Load::Playlist(id) => {
                LiveCommand::load_playlist(id.clone(), Some(*index), Some(*position_ms), false)
            }
            Load::Station(id) => LiveCommand::load_station(id.clone(), false),
            Load::Songs { ids, name } => {
                LiveCommand::load_songs(ids.clone(), name.clone(), Some(*index), Some(*position_ms), false)
            }
            Load::Artist { id, order, shuffle } => {
                LiveCommand::load_artist(id.clone(), Some((*order).into()), *shuffle, false)
            }
        },
        Press::New => LiveCommand::NewQueue {
            name: None,
            song_ids: None,
            index: None,
            position_ms: None,
            target_here: false,
            target: None,
        },
        Press::Switch { queue_id, index, here } => LiveCommand::Switch {
            queue_id: queue_id.clone(),
            index: *index,
            position_ms: None,
            target_here: *here,
            target: None,
        },
        Press::SkipAlbum => LiveCommand::SkipAlbum,
        Press::Dislike { album_id } => LiveCommand::Dislike { album_id: album_id.clone() },
        Press::Shuffle(enabled) => LiveCommand::SetShuffle { enabled: *enabled },
        Press::Repeat(mode) => LiveCommand::SetRepeat { mode: (*mode).into() },
        Press::Transfer { device_id } => LiveCommand::Transfer { to_device_id: device_id.clone() },
        Press::Edit(edit) => edit_command(edit, queue)?,
    };
    Ok(Some(cmd))
}

fn edit_command(edit: &Edit, queue: Option<&Queue>) -> Result<LiveCommand, Notice> {
    match edit {
        Edit::Append(songs) => Ok(insert_command(songs, None, None, Some(InsertAt::End))),
        Edit::PlayNext(songs) => Ok(insert_command(songs, None, None, Some(InsertAt::Next))),
        Edit::Insert { songs, place } => {
            let (after_entry_id, at) = resolve_gap(place, queue)?;
            Ok(insert_command(songs, None, after_entry_id, at))
        }
        Edit::Remove { indices, song_ids } => {
            let queue = queue.ok_or(Notice::QueueChanged)?;
            let entry_ids = resolve_entries(queue, indices, song_ids)?;
            Ok(LiveCommand::EditRemove {
                base_items_version: None,
                entry_id: None,
                entry_ids: Some(entry_ids),
            })
        }
        Edit::Move { indices, song_ids, to } => {
            let queue = queue.ok_or(Notice::QueueChanged)?;
            let entry_ids = resolve_entries(queue, indices, song_ids)?;
            Ok(LiveCommand::EditMove {
                base_items_version: Some(queue.items_version),
                entry_id: None,
                entry_ids: Some(entry_ids),
                to_index: *to,
            })
        }
    }
}

fn insert_command(
    songs: &Songs,
    base_items_version: Option<u64>,
    after_entry_id: Option<String>,
    at: Option<InsertAt>,
) -> LiveCommand {
    let (song_ids, artist_id, order, shuffle) = match songs {
        Songs::Ids(ids) => (Some(ids.clone()), None, None, false),
        Songs::Artist { id, order, shuffle } => (None, Some(id.clone()), Some((*order).into()), *shuffle),
        // Album / Disc / Playlist are resolved to Songs::Ids by `Adding` before reaching here.
        Songs::Album(_) | Songs::Disc { .. } | Songs::Playlist(_) => (Some(Vec::new()), None, None, false),
    };
    LiveCommand::EditInsert {
        base_items_version,
        after_entry_id,
        at,
        song_id: None,
        song_ids,
        artist_id,
        order,
        shuffle,
    }
}

fn resolve_gap(place: &Place, queue: Option<&Queue>) -> Result<(Option<String>, Option<InsertAt>), Notice> {
    if place.after.is_none() {
        return Ok((None, Some(InsertAt::End)));
    }
    let Some(queue) = queue else {
        return Ok((None, Some(InsertAt::End)));
    };
    let found = place.find(&queue.items).ok_or(Notice::QueueChanged)?;
    if found.after.is_none() {
        return Ok((None, Some(InsertAt::End)));
    }
    if found.at == 0 {
        return Ok((None, Some(InsertAt::Start)));
    }
    let prev = queue.entries.get(found.at - 1).ok_or(Notice::QueueChanged)?;
    Ok((Some(prev.entry_id.clone()), None))
}

fn resolve_entries(queue: &Queue, indices: &[usize], song_ids: &[String]) -> Result<Vec<String>, Notice> {
    let mut ids = Vec::with_capacity(indices.len());
    for (&index, song_id) in indices.iter().zip(song_ids) {
        let entry = queue.entries.get(index).filter(|e| e.song_id == *song_id).ok_or(Notice::QueueChanged)?;
        ids.push(entry.entry_id.clone());
    }
    if ids.is_empty() {
        return Err(Notice::QueueChanged);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::list_answer;

    #[test]
    fn maps_edits_to_entry_ids_and_positions() {
        let queue = list_answer("abc", "xxx", serde_json::json!({ "itemsVersion": 5 })).queue;
        let rm = to_live_command(
            &Press::Edit(Edit::Remove { indices: vec![1], song_ids: vec!["b".into()] }),
            Some(&queue),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            rm,
            LiveCommand::EditRemove {
                base_items_version: None,
                entry_id: None,
                entry_ids: Some(vec!["e_1".into()]),
            }
        );

        let mv = to_live_command(
            &Press::Edit(Edit::Move { indices: vec![2], song_ids: vec!["c".into()], to: 0 }),
            Some(&queue),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            mv,
            LiveCommand::EditMove {
                base_items_version: Some(5),
                entry_id: None,
                entry_ids: Some(vec!["e_2".into()]),
                to_index: 0,
            }
        );

        let ins = to_live_command(
            &Press::Edit(Edit::Insert {
                songs: Songs::Ids(vec!["x".into()]),
                place: Place::new(&queue.items, 2),
            }),
            Some(&queue),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            ins,
            LiveCommand::EditInsert {
                base_items_version: None,
                after_entry_id: Some("e_1".into()),
                at: None,
                song_id: None,
                song_ids: Some(vec!["x".into()]),
                artist_id: None,
                order: None,
                shuffle: false,
            }
        );

        let stale = to_live_command(
            &Press::Edit(Edit::Remove { indices: vec![1], song_ids: vec!["z".into()] }),
            Some(&queue),
        );
        assert_eq!(stale, Err(Notice::QueueChanged));
    }

    #[test]
    fn maps_play_and_pause_here() {
        assert_eq!(to_live_command(&Press::PlayHere, None), Ok(Some(LiveCommand::play(true))));
        assert_eq!(to_live_command(&Press::PauseHere, None), Ok(None));
    }
}
