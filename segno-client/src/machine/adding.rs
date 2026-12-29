//! What the user adds to the queue goes to Segno in the order in which it was added (REQ-CON-13). Segno puts songs into a
//! queue, not albums or playlists, so their songs are read first, and whatever was added after them waits for that.

use std::collections::VecDeque;

use super::{
    edit::{Edit, Songs},
    lane::{AddFailure, PressId, QueueList},
};

/// So many albums and playlists are read at a time.
const MOST_READS: usize = 4;

#[derive(Debug)]
struct Waiting {
    of: PressId,
    edit: Edit,
    /// The live queue when it was added.
    seen: QueueList,
    /// Exact `entryId`s captured at press time for Remove/Move (preserves duplicate-song identity).
    captured: Option<Vec<String>>,
    stage: Stage,
}

/// An answer to one that was given up says nothing about the same album added again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadId(u64);

#[derive(Debug, PartialEq)]
enum Stage {
    /// Its songs are not asked for yet.
    Unread,
    Asked(ReadId),
    Ready,
    Failed(AddFailure),
}

/// The edit with its songs, the live queue when it was added, and any captured entry IDs, or why it cannot be added.
type Next = Result<(Edit, QueueList, Option<Vec<String>>), AddFailure>;

#[derive(Debug, Default)]
pub struct Adding {
    waiting: VecDeque<Waiting>,
    /// The number of the last read.
    count: u64,
}

impl Adding {
    pub fn add(&mut self, of: PressId, edit: Edit, seen: QueueList, captured: Option<Vec<String>>) {
        let is_read_first = edit.songs().is_some_and(Songs::is_read_first);
        let stage = if is_read_first { Stage::Unread } else { Stage::Ready };
        self.waiting.push_back(Waiting { of, edit, seen, captured, stage });
    }

    pub fn has_ready(&self) -> bool {
        self.waiting.front().is_some_and(|w| !matches!(w.stage, Stage::Unread | Stage::Asked(_)))
    }

    /// What is to be read now.
    pub fn reads(&mut self) -> Vec<(ReadId, Songs)> {
        let mut asked: Vec<(ReadId, Songs)> = Vec::new();
        for waiting in &self.waiting {
            if let (Stage::Asked(id), Some(songs)) = (&waiting.stage, waiting.edit.songs())
                && !asked.iter().any(|(known, _)| known == id)
            {
                asked.push((*id, songs.clone()));
            }
        }
        let before = asked.len();
        for waiting in self.waiting.iter_mut().filter(|waiting| waiting.stage == Stage::Unread) {
            let Some(songs) = waiting.edit.songs() else { continue };
            // One answer is enough for the same album twice.
            let known = asked.iter().find(|(_, asked)| asked == songs).map(|(id, _)| *id);
            let id = match known {
                Some(id) => id,
                None if asked.len() == MOST_READS => break,
                None => {
                    self.count += 1;
                    asked.push((ReadId(self.count), songs.clone()));
                    ReadId(self.count)
                }
            };
            waiting.stage = Stage::Asked(id);
        }
        asked.split_off(before)
    }

    /// An answer that nobody waits for any more does nothing.
    pub fn answer(&mut self, id: ReadId, songs: &Result<Vec<String>, AddFailure>) {
        for waiting in self.waiting.iter_mut().filter(|waiting| waiting.stage == Stage::Asked(id)) {
            waiting.stage = match songs {
                Ok(ids) if ids.is_empty() => Stage::Failed(AddFailure::Empty),
                Ok(ids) => {
                    waiting.edit.set_songs(Songs::Ids(ids.clone()));
                    Stage::Ready
                }
                Err(why) => Stage::Failed(*why),
            };
        }
    }

    /// The one that was added first, once it is known what becomes of it.
    pub fn next(&mut self) -> Option<(PressId, Next)> {
        let is_known = |waiting: &mut Waiting| !matches!(waiting.stage, Stage::Unread | Stage::Asked(_));
        let Waiting { of, edit, seen, captured, stage } = self.waiting.pop_front_if(is_known)?;
        Some((of, if let Stage::Failed(why) = stage { Err(why) } else { Ok((edit, seen, captured)) }))
    }

    /// Another queue is live. What has a place in the one before is not added. Says which these are.
    pub fn queue_changed(&mut self, queue_id: &str) -> Vec<PressId> {
        let mut over = Vec::new();
        self.waiting.retain(|waiting| {
            let stays = !waiting.edit.has_place() || waiting.seen.is_of(queue_id);
            over.extend((!stays).then_some(waiting.of));
            stays
        });
        over
    }

    /// Nothing that waits is wanted any more. Says which these are.
    pub fn clear(&mut self) -> Vec<PressId> {
        if !self.waiting.is_empty() {
            tracing::info!(count = self.waiting.len(), "what still waited to be added is not");
        }
        self.waiting.drain(..).map(|waiting| waiting.of).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str) -> Songs {
        Songs::Album(id.into())
    }

    fn append(songs: Songs) -> Edit {
        Edit::Append(songs)
    }

    fn ids(ids: &str) -> Vec<String> {
        ids.chars().map(String::from).collect()
    }

    fn sent(adding: &mut Adding) -> Vec<Result<Edit, AddFailure>> {
        std::iter::from_fn(|| adding.next()).map(|next| next.1.map(|(edit, _, _)| edit)).collect()
    }

    fn added(songs: impl IntoIterator<Item = Songs>) -> Adding {
        let mut adding = Adding::default();
        songs.into_iter().for_each(|songs| adding.add(PressId(1), append(songs), QueueList::default(), None));
        adding
    }

    #[test]
    fn everything_goes_out_in_the_order_it_was_added() {
        let list = Songs::Playlist("p".into());
        let mut adding = added([album("one"), Songs::Ids(ids("x")), album("two"), list.clone()]);
        let reads = adding.reads();
        let [(one, _), (two, _), (three, _)] = reads[..] else { panic!("{reads:?}") };
        assert_eq!(
            reads.into_iter().map(|read| read.1).collect::<Vec<_>>(),
            [album("one"), album("two"), list]
        );
        assert_eq!(adding.reads(), [], "each is read once");
        adding.answer(two, &Ok(ids("cd")));
        assert_eq!(sent(&mut adding), [], "the first one is not there yet");
        adding.answer(one, &Ok(ids("ab")));
        let songs = |list: &str| Ok(append(Songs::Ids(ids(list))));
        assert_eq!(sent(&mut adding), [songs("ab"), songs("x"), songs("cd")]);
        adding.answer(three, &Ok(Vec::new()));
        assert_eq!(sent(&mut adding), [Err(AddFailure::Empty)]);
        assert!(adding.waiting.is_empty());
    }

    #[test]
    fn ten_albums_are_read_a_few_at_a_time() {
        let mut adding = added((0..10).map(|number| album(&number.to_string())));
        let mut open = adding.reads();
        assert_eq!(open.len(), MOST_READS);
        let mut order = Vec::new();
        // The newest answer comes first.
        while let Some((id, of)) = open.pop() {
            let Songs::Album(name) = of else { unreachable!() };
            adding.answer(id, &Ok(vec![name]));
            order.extend(sent(&mut adding));
            open.extend(adding.reads());
            assert!(open.len() <= MOST_READS);
        }
        let expected: Vec<_> = (0..10).map(|id| Ok(append(Songs::Ids(vec![id.to_string()])))).collect();
        assert_eq!(order, expected);
    }

    #[test]
    fn the_same_album_twice_is_read_once() {
        let mut adding = added([album("one")]);
        let [(id, _)] = adding.reads()[..] else { panic!() };
        adding.add(PressId(1), append(album("one")), QueueList::default(), None);
        assert_eq!(adding.reads(), []);
        adding.answer(id, &Ok(ids("a")));
        assert_eq!(sent(&mut adding).len(), 2);
    }

    #[test]
    fn an_answer_from_before_does_not_count() {
        let mut adding = added([album("one")]);
        let [(old, _)] = adding.reads()[..] else { panic!() };
        adding.clear();
        adding.add(PressId(1), append(album("one")), QueueList::default(), None);
        let [(new, _)] = adding.reads()[..] else { panic!() };
        adding.answer(old, &Err(AddFailure::NoAnswer));
        assert_eq!(sent(&mut adding), []);
        adding.answer(new, &Ok(ids("a")));
        assert_eq!(sent(&mut adding), [Ok(append(Songs::Ids(ids("a"))))]);
    }
}
