//! Maps desktop `Press` actions into `segno_core::api::LiveCommand`s.

use segno_core::api::{InsertAt, LiveCommand};

use crate::{
    api::{LiveView, Queue, QueueState},
    machine::{
        edit::{Edit, Place, Songs},
        lane::{Load, Notice, Press},
    },
};

/// Translates a desktop `Press` into a Connect v2 `LiveCommand`.
/// Returns `Ok(None)` for `Press::PauseHere` (handled locally via `Event::PauseHere`),
/// or `Err(Notice::QueueChanged)` if an index/song edit cannot be matched to the current queue entries.
pub(crate) fn to_live_command(
    press: &Press,
    view: Option<&LiveView>,
    can_play: bool,
    own_device: &str,
) -> Result<Option<LiveCommand>, Notice> {
    let queue = view.and_then(|v| v.queue.as_ref());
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
            // On a playable desktop, clicking a queue row while paused/stopped starts playback here
            // unless another device is actively playing (I5). Ignore server-auto-populated `lastPlayer`.
            let other_active =
                view.and_then(|v| v.active_player.as_ref()).is_some_and(|ap| ap.device_id != own_device);
            let is_paused = queue.is_some_and(|q| q.state != QueueState::Playing);
            let target_here = can_play && is_paused && !other_active;
            LiveCommand::Jump {
                entry_id,
                song_id: Some(song_id.clone()),
                index: Some(*index),
                position_ms: None,
                target_here,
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
        Press::Edit(edit) => edit_command(edit, queue, None)?,
    };
    Ok(Some(cmd))
}

/// Converts a resolved `Edit` into a `LiveCommand`, preferring pre-captured `captured_entry_ids`
/// (captured when the user pressed Remove/Move so duplicate songs keep their exact `entryId` identity).
pub(crate) fn edit_command(
    edit: &Edit,
    queue: Option<&Queue>,
    captured_entry_ids: Option<&[String]>,
) -> Result<LiveCommand, Notice> {
    match edit {
        Edit::Append(songs) => Ok(insert_command(songs, None, None, Some(InsertAt::End))),
        Edit::PlayNext(songs) => Ok(insert_command(songs, None, None, Some(InsertAt::Next))),
        Edit::Insert { songs, place } => {
            let (after_entry_id, at) = resolve_gap(place, queue)?;
            Ok(insert_command(songs, None, after_entry_id, at))
        }
        Edit::Remove { indices, song_ids } => {
            let queue = queue.ok_or(Notice::QueueChanged)?;
            let entry_ids = match captured_entry_ids {
                Some(captured) => {
                    let surviving: Vec<String> = captured
                        .iter()
                        .filter(|eid| queue.entries.iter().any(|e| e.entry_id == **eid))
                        .cloned()
                        .collect();
                    if surviving.is_empty() {
                        return Err(Notice::QueueChanged);
                    }
                    surviving
                }
                None => resolve_entries(queue, indices, song_ids)?,
            };
            Ok(LiveCommand::EditRemove {
                base_items_version: None,
                entry_id: None,
                entry_ids: Some(entry_ids),
            })
        }
        Edit::Move { indices, song_ids, to } => {
            let queue = queue.ok_or(Notice::QueueChanged)?;
            let entry_ids = match captured_entry_ids {
                Some(captured) => {
                    let surviving: Vec<String> = captured
                        .iter()
                        .filter(|eid| queue.entries.iter().any(|e| e.entry_id == **eid))
                        .cloned()
                        .collect();
                    if surviving.is_empty() {
                        return Err(Notice::QueueChanged);
                    }
                    surviving
                }
                None => resolve_entries(queue, indices, song_ids)?,
            };
            let max_to = queue.entries.len().saturating_sub(entry_ids.len());
            Ok(LiveCommand::EditMove {
                base_items_version: Some(queue.items_version),
                entry_id: None,
                entry_ids: Some(entry_ids),
                to_index: (*to).min(max_to),
            })
        }
    }
}

/// Captures exact `entryId`s for `Remove`/`Move` at press time so queued edits preserve duplicate-song identity.
pub(crate) fn capture_entry_ids(edit: &Edit, queue: Option<&Queue>) -> Option<Vec<String>> {
    let queue = queue?;
    let (indices, song_ids) = match edit {
        Edit::Remove { indices, song_ids } | Edit::Move { indices, song_ids, .. } => (indices, song_ids),
        _ => return None,
    };
    resolve_entries(queue, indices, song_ids).ok()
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
        let view = LiveView { queue: Some(queue.clone()), ..LiveView::default() };
        let rm = to_live_command(
            &Press::Edit(Edit::Remove { indices: vec![1], song_ids: vec!["b".into()] }),
            Some(&view),
            true,
            "me",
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
            Some(&view),
            true,
            "me",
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
            Some(&view),
            true,
            "me",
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
            Some(&view),
            true,
            "me",
        );
        assert_eq!(stale, Err(Notice::QueueChanged));
    }

    #[test]
    fn paused_jump_targets_here_on_playable_desktop() {
        let queue = list_answer("abc", "xxx", serde_json::json!({ "state": "paused" })).queue;
        let paused_view = LiveView {
            queue: Some(queue),
            play_target: Some(crate::api::PlayTarget {
                device_id: Some("phone".into()),
                device_name: Some("Phone".into()),
            }),
            ..LiveView::default()
        };
        let jump =
            to_live_command(&Press::Jump { index: 1, song_id: "b".into() }, Some(&paused_view), true, "me")
                .unwrap()
                .unwrap();
        assert!(
            matches!(jump, LiveCommand::Jump { target_here: true, entry_id: Some(ref e), .. } if e == "e_1")
        );

        // Remote-only client never sets targetHere on Jump.
        let remote_jump =
            to_live_command(&Press::Jump { index: 1, song_id: "b".into() }, Some(&paused_view), false, "me")
                .unwrap()
                .unwrap();
        assert!(matches!(remote_jump, LiveCommand::Jump { target_here: false, .. }));

        // Playing queue forwards jump without stealing playback.
        let playing_q = list_answer("abc", "xxx", serde_json::json!({ "state": "playing" })).queue;
        let playing_view = LiveView { queue: Some(playing_q), ..LiveView::default() };
        let playing_jump =
            to_live_command(&Press::Jump { index: 1, song_id: "b".into() }, Some(&playing_view), true, "me")
                .unwrap()
                .unwrap();
        assert!(matches!(playing_jump, LiveCommand::Jump { target_here: false, .. }));
    }

    #[test]
    fn captured_entry_ids_do_not_remove_surviving_duplicate() {
        let before = list_answer("aab", "xxx", serde_json::json!({})).queue;
        let edit = Edit::Remove { indices: vec![0], song_ids: vec!["a".into()] };
        let captured = capture_entry_ids(&edit, Some(&before)).unwrap();
        assert_eq!(captured, vec!["e_0"]);

        // Another device already removed e_0; only e_1 ("a") remains.
        let mut after = before;
        after.entries.remove(0);
        after.items.remove(0);
        assert_eq!(edit_command(&edit, Some(&after), Some(&captured)), Err(Notice::QueueChanged));
    }

    #[test]
    fn maps_play_and_pause_here() {
        assert_eq!(to_live_command(&Press::PlayHere, None, true, "me"), Ok(Some(LiveCommand::play(true))));
        assert_eq!(to_live_command(&Press::PauseHere, None, true, "me"), Ok(None));
    }
}
