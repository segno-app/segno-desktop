//! How a press looks on the wire (§7.9.5, §7.9.7).

use serde_json::{Value, json};

use crate::{
    api::Repeat,
    machine::{
        edit::{Edit, Songs},
        holder::{Body, Cause, Place, Write},
        lane::{ArtistOrder, Load, Press},
    },
};

/// `PATCH /queues/{id}/playback` (§7.6): the body and the headers.
pub fn playback(write: &Write) -> (Value, Vec<(&'static str, String)>) {
    let at = |place: &Place| json!({ "currentIndex": place.index, "songId": place.song_id, "positionMs": place.ms });
    let mut body = match &write.body {
        Body::Track { place, .. } | Body::Paused(Some(place)) | Body::Finished(place) => at(place),
        Body::Seek { ms } | Body::Heartbeat { ms } => json!({ "positionMs": ms }),
        Body::Paused(None) | Body::Playing => json!({}),
    };
    let more = match &write.body {
        Body::Track { cause, playing, .. } => {
            json!({ "kind": "track", "cause": name(*cause), "state": if *playing { "playing" } else { "paused" } })
        }
        Body::Seek { .. } => json!({ "kind": "seek" }),
        Body::Heartbeat { .. } => json!({ "kind": "heartbeat" }),
        Body::Paused(_) => json!({ "kind": "state", "state": "paused" }),
        Body::Playing => json!({ "kind": "state", "state": "playing" }),
        Body::Finished(_) => {
            json!({ "kind": "state", "state": "stopped", "finished": true, "release": true })
        }
    };
    if let (Some(body), Value::Object(more)) = (body.as_object_mut(), more) {
        body.extend(more);
    }
    let mut headers = vec![("Segno-Lease", write.lease_id.clone())];
    headers.extend(write.if_match.map(|version| ("If-Match", format!("\"{version}\""))));
    if let Some((id, error)) = &write.command {
        headers.push(("Segno-Command", id.clone()));
        headers.extend(error.map(|error| ("Segno-Command-Error", error.into())));
    }
    (body, headers)
}

fn name(cause: Cause) -> &'static str {
    match cause {
        Cause::Auto => "auto",
        Cause::Next => "next",
        Cause::Previous => "previous",
        Cause::Jump => "jump",
        Cause::Repeat => "repeat",
        Cause::Resume => "resume",
    }
}

/// The path and the body of the request.
pub fn request(press: &Press, id: &str) -> (&'static str, Value) {
    if let Press::Transfer { device_id } = press {
        return ("live/transfer", json!({ "commandId": id, "toDeviceId": device_id }));
    }
    let (path, mut body) = match press {
        Press::Edit(change) => ("live/edit", edit(change)),
        press => ("live/command", action(press)),
    };
    body["commandId"] = id.into();
    (path, body)
}

fn action(press: &Press) -> Value {
    match press {
        Press::Play => json!({ "action": "play" }),
        Press::PlayHere => json!({ "action": "play", "target": "here" }),
        Press::Pause => json!({ "action": "pause" }),
        Press::Next => json!({ "action": "next" }),
        Press::Previous => json!({ "action": "previous" }),
        Press::Seek { position_ms } => json!({ "action": "seek", "positionMs": position_ms }),
        Press::Jump { index, song_id } => json!({ "action": "jump", "index": index, "songId": song_id }),
        Press::Load { what, index, position_ms } => {
            let mut body = load(what);
            body["action"] = "load".into();
            // A station and an artist have a place of their own.
            if !matches!(what, Load::Station(_) | Load::Artist { .. }) {
                body["index"] = (*index).into();
                body["positionMs"] = (*position_ms).into();
            }
            body
        }
        Press::New => json!({ "action": "new" }),
        Press::Switch { queue_id, index, here } => {
            let mut body = json!({ "action": "switch", "queueId": queue_id });
            if let Some(index) = index {
                body["index"] = (*index).into();
            }
            if *here {
                body["target"] = "here".into();
            }
            body
        }
        Press::SkipAlbum => json!({ "action": "skipAlbum" }),
        Press::Dislike { album_id: Some(album) } => json!({ "action": "dislike", "albumId": album }),
        Press::Dislike { album_id: None } => json!({ "action": "dislike" }),
        Press::Shuffle(on) => json!({ "action": "shuffle", "on": on }),
        Press::Repeat(mode) => json!({ "action": "repeat", "mode": repeat(*mode) }),
        // These have endpoints of their own, see `request`.
        Press::Transfer { .. } | Press::Edit(_) => json!({}),
        // Never sent: the machine carries it out alone.
        Press::PauseHere => json!({}),
    }
}

fn load(what: &Load) -> Value {
    match what {
        Load::Album(id) => json!({ "albumId": id }),
        Load::Playlist(id) => json!({ "playlistId": id }),
        Load::Station(id) => json!({ "stationId": id }),
        Load::Songs { ids, name: Some(name) } => json!({ "songIds": ids, "name": name }),
        Load::Songs { ids, name: None } => json!({ "songIds": ids }),
        Load::Artist { id, order, shuffle } => {
            json!({ "artistId": id, "order": artist_order(*order), "shuffle": shuffle })
        }
    }
}

fn edit(edit: &Edit) -> Value {
    let (op, songs) = match edit {
        Edit::Append(songs) => ("append", songs),
        Edit::PlayNext(songs) => ("playNext", songs),
        Edit::Insert { songs, .. } => ("insert", songs),
        Edit::Remove { indices, song_ids } => {
            return json!({ "op": "remove", "indices": indices, "songIds": song_ids });
        }
        Edit::Move { indices, song_ids, to } => {
            return json!({ "op": "move", "indices": indices, "songIds": song_ids, "at": to });
        }
    };
    let mut body = match songs {
        Songs::Ids(ids) => json!({ "songIds": ids }),
        Songs::Artist { id, order, shuffle } => {
            json!({ "artistId": id, "order": artist_order(*order), "shuffle": shuffle })
        }
        // Never sent: the machine asks for their songs first.
        Songs::Album(_) | Songs::Disc { .. } | Songs::Playlist(_) => json!({}),
    };
    body["op"] = op.into();
    if let Edit::Insert { place, .. } = edit {
        body["at"] = place.at.into();
        // An empty id stands for the end of the list.
        body["songId"] = place.after.as_deref().unwrap_or_default().into();
    }
    body
}

fn artist_order(order: ArtistOrder) -> &'static str {
    match order {
        ArtistOrder::Discography => "discography",
        ArtistOrder::Newest => "newest",
        ArtistOrder::Best => "best",
    }
}

fn repeat(mode: Repeat) -> &'static str {
    match mode {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playback_write_has_its_lease_and_what_it_answers() {
        let write = Write {
            queue_id: "q_1".into(),
            lease_id: "ls_1".into(),
            if_match: Some(7),
            body: Body::Heartbeat { ms: 5 },
            command: Some(("c_1".into(), Some("no_audio"))),
        };
        let (body, headers) = playback(&write);
        assert_eq!(body, json!({ "kind": "heartbeat", "positionMs": 5 }));
        let headers: Vec<_> = headers.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let wanted = [
            ("Segno-Lease", "ls_1"),
            ("If-Match", "\"7\""),
            ("Segno-Command", "c_1"),
            ("Segno-Command-Error", "no_audio"),
        ];
        assert_eq!(headers, wanted);
    }
}
