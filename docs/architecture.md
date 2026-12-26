# Segno desktop: architecture

How the core and the apps are built so that they meet `requirements.md`. Section numbers (§) are
Segno's contract, `api-v1.md` (`AGENTS.md` has the link). The reasons for the main choices are in section 13.

## 1. The whole in one page

```
 linux/ (GTK, libadwaita)          windows/ (WinUI 3, C#)
   pages, theme, MPRIS, secrets      pages, theme, SMTC, secrets
        │  commands ▼     ▲ updates        │
 ───────┴──────────────── plain data ──────┴──────────
 segno-client
   driver: one task that owns the state and carries out effects
     └─ machine: pure logic (event in → new state and effects out)
          link · live · playback · plays · ratings · colour
   services: http · push · library · covers · files
        │  player commands ▼     ▲ player events
 ───────┴──────────────── Player trait ───────────────
 segno-player-mpv: libmpv on its own thread
```

- **The machine decides, the driver acts.** Every rule about the queue, the lease, pauses and colours is in the machine.
  It has no thread, clock, network or file, so each timing case is a test that runs in microseconds.
- **One owner.** Only the driver touches the machine. There are no locks around playback state and no callback can
  change it halfway through a decision.
- **The app draws and forwards.** It sends commands, shows the latest state, and has no playback rule of its own.

## 2. Parts

| Folder | Crate | May depend on |
|---|---|---|
| `segno-client/` | the core | no UI toolkit, desktop service or player |
| `segno-client/src/machine/` | module of the core | the standard library and the core's own data types only |
| `segno-player-mpv/` | libmpv behind the `Player` trait | `segno-client`, libmpv |
| `linux/` | Segno for Linux | the first two, gtk4-rs, libadwaita-rs |
| `windows/` | the app in C#, through the binding crate `segno-client-ffi` | the first two |
| `mac/` | the app in Swift, through the same binding crate (section 14) | the first two |

One Cargo workspace, one lock file, a pinned stable toolchain. `scripts/check` runs everything a commit must pass:
format, lints, tests, the dependency rule (REQ-LIB-01), the colour rule (REQ-COL-04), and `cargo check` of the core and
the player crate for Windows.

## 3. The machine

```rust
fn handle(&mut self, now: Now, event: Event) -> Vec<Effect>
```

`Now` holds two times: **steady** milliseconds, which never jump and also count while the computer sleeps
(`CLOCK_BOOTTIME` on Linux, not Rust's `Instant`), and the **wall** clock, used only for the plays outbox and to notice
a gap. Everything that takes time comes back later as an event.

**A gap counts as waking.** When a timer fires more than 10 s late, or the wall clock ran 10 s or more ahead of the
steady one, the driver first silences the player and then sends `woke`. A frozen virtual machine shows neither: all its
clocks stop and go on together. Only Segno's clock gives it away. The driver compares the time in every answer
(`Segno-Server-Time`) and push message (`serverTime`) with the steady clock; when Segno's time jumped 10 s or more ahead of the largest
difference seen so far, that is a gap too. The next heartbeat brings such an answer, so after a thaw music may go on for
`renewMs` (30 s) at most.

| Events in | Effects out |
|---|---|
| a command from the app | `Call { id, request }` to Segno |
| an answer or failure of a call, with its id | `Player(command)` |
| a push event, connected, disconnected | `WakeAt(time)`, the one next time |
| a player event, with its song-start id | `Save(file, content)` |
| a timer | `Publish(update)` to the app |
| woke, about to sleep, quit | `Log(entry)`, `Done(what)` |

Rules for the code in the machine:

- **States are enums, not flags.** What only makes sense while playing is stored inside the `Playing` state and is gone
  with it.
- **Every asynchronous answer carries an id**: calls, timers, reads and song starts. An answer no longer awaited is
  dropped, with one exception: a late grant is ended, never dropped (§4.2).
- **Effects are carried out in order.** Two effects of one event are never swapped.
- **An impossible event is logged and ignored**, never a panic.

### 3.1 Its modules

| Module | Decides | Requirements |
|---|---|---|
| `link` | connected, reconnecting, unreachable, signed out; backoff; polling while push is down | SES-04, 06 to 08 |
| `live` | the one accepted live view; drops older ones; the position | CON-01, 02 |
| `lane` | where a press goes, the order of presses, command ids, results | CON-03 to 12 |
| `holder` | playing on this computer: lease, writes, starts, pauses, heartbeats | PLY-01 to 11, 13 |
| `plays` | which plays Segno could not see, and the outbox | PLY-12 |

The machine passes events on to them, and holds back the presses that depend on what `holder` still has to tell Segno. A
module never changes another one's state. `ratings` (pending and confirmed ratings, QUE-09) and `colour` (whose colour the
window shows, COL-01, 02, 06, 07) have the same form, but the driver holds them, because no playback depends on them.

### 3.2 The live view

- `live.updated` and `GET /live` both end in one function that accepts or drops a view. For the same queue, a lower
  `version` is dropped. Views of different queues are ordered by push event id. An answer to `GET /live` counts as of
  when it was asked, and is dropped when a push event came since.
- **While push is down**, `GET /queues` is polled as §11.3 says, and a changed answer is followed by `GET /live`. In
  place of the change feed, the visible page is read again every 5 min and when push is back. A connection without a
  ping or event for 2 × `heartbeatMs` counts as down (§11.1).
- A new connection starts with a full view (§7.9.3) and is accepted whatever came before, so a restarted or restored
  Segno is followed too.
- **Position** is published as an anchor: place, the core's steady time, running or not, and the song's length. The app
  works out the current place itself with `client.steady_now()`, so the core sends nothing while a song just plays. The
  anchor is `positionMsAt` at the moment the frame arrived. Segno's clock is never compared with this computer's.
- **While this computer plays, the player's own place is shown**, not Segno's echo of it. The song is
  marked in the list that is shown (REQ-CON-01), which can be older or newer than the one the holder plays from: at Segno's
  current row when Segno was told of this start, at the nearest copy otherwise, and nowhere while the list does not have the
  song or another queue is shown. Writes go on naming the holder's own row.

## 4. Playing on this computer

### 4.1 States

```
               grant: play_here, or queue.command with a lease
 Following ──────────────────────────────────────────▶ Starting
     ▲ ▲ ▲                                               │   │
     │ │ └── stop, refused, too late ────────────────────┘   │ sound, and the write that says so
     │ └──── stop, lease_lost ──────────────────── Playing ◀─┘
     │                                               │ pause, end of queue, failure, suspend, sign-out, quit
     └──── answered, or nothing left to tell ──── Leaving ◀── also from Starting
```

| State | Holds | Meaning |
|---|---|---|
| `Following` | nothing | Another device plays, or nobody. The player is empty. The app shows Segno's view. |
| `Starting` | the grant, the wanted end state, the step: `Reading` the queue or `WaitingForSound` | Nothing sounds yet. |
| `Playing` | the grant, the list, the current song start, the ledger (§4.4), the next heartbeat | This computer is the player. |
| `Leaving` | the ended grant, one leaving write and its retries | Silent. Segno may not know yet. |

While following, nothing is loaded into the player. A paused copy of the other device's song
would have to be kept in step. The price is that a start waits for the stream.

### 4.2 Grants

A **grant** is one record: lease id, queue, where it came from (an own press, or a routed command with its id and
action), the queue version it was given at, and its deadline.

1. **An expired command is dropped** when its `expiresAt` is before the `serverTime` of its frame (§7.9.8). Both times
   are Segno's. This holds for commands that start or move playback: `stop` is judged by rule 7, and `items` is always
   read.
2. **Deadline of a routed start**: arrival + (`expiresAt` − `serverTime`), at most `resultTimeoutMs`. No sound starts in
   the last second before it, so that the confirming write can still arrive. The answer to that write is waited for
   until 1 s after the deadline. Confirmed means: the write was answered, or a live view shows this computer as the
   holder with a `playedAt` newer than at the grant, which an edit from elsewhere does not move (§7.1). For a takeover
   any view with this computer as holder will do, because
   there the lease moves only on confirmation (§7.9.7). Not confirmed in time: the sound stops and, because the write
   may still arrive, the grant ends through `Leaving`, never silently: first with the refusal, which cannot confirm a
   takeover, then, if Segno accepts that, the start had arrived and `paused` follows.
3. **Deadline of an own start**: 10 s without sound, then `Leaving`, with a notice.
4. **A new lease** starts `Starting` afresh, from any state. **The same lease again** keeps the ledger. While `Playing`,
   a `play` with it only confirms with a heartbeat and the sound goes on; `load`, `switch` and `jump` go to their place.
   A lease granted before the one held here is over already (§7.9.4): its answer was slower than the command after it. When a
   newer grant ends a routed start, or comes before its command, that command is still confirmed, with a heartbeat of
   the new lease. Its sender would wait in vain otherwise.
5. **A grant nobody wants any more is ended, never ignored.** When the press behind it was followed by Pause, was
   overtaken by a later `load` or `switch`, or ended without an answer, or the computer slept meanwhile, the grant goes straight to `Leaving`. A lease can also be granted
   without the answer reaching us: when a live view shows this computer as the holder while it holds nothing, and no
   press waits for its answer, for 2 s, the core reads `GET /live` and ends the lease it finds there. This is checked with every
   live view, so also after the connection was gone, and whenever a press ends without an answer.
6. **A start that fails** is refused with `Segno-Command-Error` when it was routed. An own start goes to `Leaving`, and
   the app shows why.
7. **Who stops us**: a `stop` that names this lease, or names none and was sent after this lease's `grantedAt` for this
   queue; and `lease_lost` as the answer to a write with this lease. Nothing else. A live view that shows another
   holder, none, or another live queue only makes a heartbeat go out at once, and so does push when it comes back: the
   answer says for certain whether the lease is still ours, so a missed `stop` shows within a moment (REQ-PLY-04, 06).
8. **Before sound, a routed start's lease is written with only for that start's own refusal, or for the pause that ends
   it.** Any other write would confirm the start (§7.9.7) and move the music to a silent computer. A takeover has only
   the refusal.

**Presses during `Starting`:**

| Press | `Reading` | `WaitingForSound` |
|---|---|---|
| Pause here, own start | `Leaving` | `Leaving` |
| Pause here or a routed `pause`, routed `play`, `load`, `switch` | `Leaving` at once. Its writes confirm the start, and those it took the place of, without a fault. One write names one command: with several a write that changes nothing (`state: playing`) goes before the one that pauses, because that one ends the lease | the same |
| Pause here, takeover | the start is dropped and `pause` goes to Segno, which ends the transfer and pauses the old player | the same |
| Next, Previous, picked song, Seek here | kept, applied when the list is there | applied; the start goes on with the new place |
| `PauseHere`, own or routed start | `Leaving`, as with Pause here | the same |
| `PauseHere`, takeover | refused with `cannot_play`; the old player goes on | the same |
| Routed `pause`, own start | `Leaving`, which confirms it | the same |
| Routed `pause`, takeover | does not come: Segno cancels the transfer itself. If it does all the same, it is kept until the start is confirmed | the same |
| Routed `next`, `previous`, `seek`, `jump` | kept until the start is confirmed (rule 8), then carried out or refused. When the start fails, its lease is gone and no write can name them any more: Segno reports them as unanswered | carried out after the start is confirmed, each with a write of its own |
| Quit, suspend, sign-out | routed: refused; own: `Leaving` | the same |

One write names one command. The start's own confirmation always goes first.

**A Pause here that another device overtook** goes to Segno as a press, so that the music stops there too: when the first
leaving write gets `lease_lost`, or a `stop` comes before its answer. Not after a write without an answer, because by then
somebody may have pressed Play elsewhere.

**`PauseHere`** pauses this computer only, for lost headphones. Nothing about it goes to Segno but the write that ends the
lease here, so another device is never paused, also not when it overtook this pause. Presses that can start music only
here (`PlayHere`, a switch to here, Play On to here) and were not sent yet are dropped; sent ones are not repeated. The
others may be for another device: they go on, and only a grant for this computer is given back (rule 5).
A press that Segno sends back to this computer keeps that mark, and a start that a pause ended is not sent again.

Between the last song and the station that Segno starts by itself (§7.9.12), nothing plays here that could be paused. When
`PauseHere` comes while the end is written or while Segno's view announces the station, that start is refused with
`cannot_play`, and Segno makes the finished queue live again. Only a `switch` without `from`, within 6 s after the end is
written, and not once something was pressed here that starts music.

**Routed commands that bring no lease**, when nothing plays here: Segno still thought that this computer was the player.

| State | `pause` | Anything else |
|---|---|---|
| `Leaving` | confirmed on the leaving write | an own press that came back this way is sent again once the leaving write is answered; one from another device is refused on the leaving write |
| `Following` | ignored; its failure says nothing when it was our own | ignored; Segno reports it as failed |

### 4.3 Leaving: pause, end, quit

- The sound stops first, at once, or fades out after a pressed Pause (REQ-SND-08). Then one **leaving write** ends the lease: `state: paused`. When Segno was not told
  the song that plays, it is a `track` write with that song and `paused`, so the place is kept (REQ-PLY-02, 09). When
  the place is not known (paused while the queue was still being read), it is a bare `paused`.
- **The end of the queue** is always a `state` write: `stopped`, `finished`, `release` (§7.7). A song not told yet gets
  its `track` write before it.
- **Retries** follow §4.4 rule 6. They carry `If-Match` with the version from §4.4 rule 3, the first attempt does not. A
  conflict that shows another current item, or another player since, ends the retries: the newer place wins. Only when
  the lease is still ours and Segno shows the other item as playing here, a bare `paused` follows, so that silence is not
  shown as playing. There is no
  time limit: a place that arrives hours later is still the right one when nobody played since.
- `finished` is retried for 10 s at most and never after the computer slept. Otherwise Segno would start the DJ long
  after the music ended (REQ-CON-04). When it is given up, a `track` write with the last song and `paused` takes its
  place, so that the place is not lost.
- **The barrier** (REQ-PLY-03). A press that needs Segno sends a waiting leaving write at once and waits for its answer,
  at most 2 s. Then it goes out anyway. **Any grant cancels a leaving write that was not sent.** One that was in flight
  may end a lease granted meanwhile: when its answer arrives after a grant of the same lease, or it had no answer and
  the next write gets `lease_lost`, the core asks for Play again, once.
- **A press the core sends again by itself gets a new `commandId`.** With the old one Segno would repeat its first
  answer and do nothing (§7.9.5).
- The barrier also holds for `track` and `seek` writes that Segno has not confirmed yet, so Play On takes the right
  place along.
- **Quit**: the write in flight is waited for at most 0.5 s, then the leaving write goes out. An older write that lands
  after it gets `lease_lost` and changes nothing. The push connection is closed with 4000 in every case, then comes
  `Done(Quit)`, 2 s after the start at the latest. Undecided plays are in the file before that (REQ-PLY-12, DSK-10). The
  app must not end before `Done(Quit)`: see 9.3 below.
  Meanwhile ratings on their way are waited for, 0.5 s at most and within the same 2 s: a sign-out ends the token right afterwards. Queue
  edits are not.
- **Suspend**: the same without closing for good, then `Done(ReadyToSleep)`. The app holds the system's delay lock until
  then. After waking all timers are checked again, push reconnects, and nothing plays by itself (REQ-DSK-06).
- **Sign-out**: leaving write, then logout, then the token is deleted. Signed out by Segno (1008, or 401 `unauthorized`): the sound
  stops and nothing more is written.

### 4.4 The ledger: what is true here, and what Segno knows

The holder keeps two things apart: **here** (the song, its place, playing or not, and the song starts that wait with
their causes) and **told** (what Segno has confirmed: the start id, Segno's current item, the version, `playedAt`). A
write is made from the difference.

1. One write is in flight at a time, for at most 5 s. The next one is made when it is answered or given up.
2. While writes get through, every song start is written in order with its true cause, so Segno sees every change
   (§7.6). Seeks waiting behind each other become one. A heartbeat goes out when nothing else waits.
3. Every write carries `If-Match`, except the first leaving write and the confirmation of a takeover. So an old write
   that lands late changes nothing. The version is the one of the last answered write, or of a queue whose list and item
   were taken into the ledger. **A live view alone never raises it** (§7.4).
4. **A write without an answer** (network, time, 5xx):
   - A heartbeat: the next one tells the present place. A seek is sent again as a seek, because a heartbeat sends no
     event to the other devices (§7.6). The song start stays told.
   - A `track` write may have arrived. The queue is read first. **It arrived if the queue shows that item, `playedBy` is
     this computer and `playedAt` is newer than in the last answer.** Only grants and the holder's own `track`, `seek`
     and `state` writes move `playedAt` (§7.1), so an edit from the phone does not disturb the check, and a repeated
     song is told apart. The same check is made on `current` in a conflict, before anything is told again.
   - Song starts that waited meanwhile are dropped. Only the one that plays now is told, with its own cause, because
     Segno never heard of it. A start Segno has confirmed is not told again with its cause: that would count as a new
     play (§7.9.13).
5. **Segno's current item is not the one it was told last**: somebody pressed Next or picked a song
   elsewhere while we could not be reached, and Segno moved by itself (§7.9.5). That press is followed: Segno's item
   starts here with cause `resume`. Only when the user pressed something here after the last answered write does our
   song win, and is told with its cause. A song that merely went on here by itself is no press.
6. Retries wait 1, 2, 5 and then 10 s, and go out at once when push is back, the computer woke, or a press waits.
7. `Segno-Command` goes on the first write that shows the command done, or on a heartbeat. One that leads nowhere is
   refused on a heartbeat with `Segno-Command-Error`: `song_unavailable`, or `superseded` by a later press. Never with
   `cannot_play` while something plays here: Segno takes the lease back for that one and pauses the queue (§7.9.9).
8. **A jump that does not fit the list here** waits for the next read, because the live view can show an edit before the
   list is read again. So does a jump from another device that names no song, while a read is due: it means a place in
   Segno's list. Segno passes `songId` on when the device sent it (§7.9.8).
   A read sent before the edit does not count. Without an answer the jump is refused, and a later press replaces it.

**Answers to a write:**

| Answer | What follows |
|---|---|
| 200 | told; the version is taken |
| `version_conflict` | `current` is checked for a write of ours that did arrive (rule 4), its version, list and item are taken (rule 5), and the difference is made again. If `current` is paused **and Segno was last told that it plays**, playback pauses here, unless no write got through for as long as the lease lives (`expiresAt` − `grantedAt`): then the pause is only Segno's expiry, and the music goes on (§7.9.4). The live view names an expiry too (`lastPlayer.state: dropped`), but `current` does not, and it can come first; a wrong guess costs one refused write (`lease_lost`). A start not confirmed yet is written again: its queue is paused until then |
| `index_mismatch` | the song is looked up in the list of `current` and the write is made again, also a leaving write. Only when the song is gone there does a leaving write go without a place |
| `lease_lost`, 404 | stop, nothing more is written |
| 401 `unauthorized` | signed out |
| 5xx, no answer, a 401 without Segno's code | rule 4 |

412 is read as 409 (§2.3).

### 4.5 Songs, lists and starts

- Each time a song starts it gets a **song-start id** from the core. Every player command and event carries it.
- The player holds at most two songs: the current one and the prepared next one. Which one is next follows list and
  repeat mode (§7.9.15). **Items whose song is gone are skipped** for next, previous and start; Segno's own index is
  always the one written. With nothing left to play, a start is refused as `song_unavailable`.
- `Advanced` comes when the next song is **heard**. libmpv turns to it about a quarter of a second earlier, while the sound
  output still plays the end of the song before; until then Next, Pause, Seek and the place belong to that song. A next
  song that changes in that time can be heard for up to 40 ms before the right one starts.
- `Advanced { from, to }` is always believed when `from` is the current start: the player has moved on. A withdrawn next
  song keeps its id until the player has confirmed the change. If it plays all the same and is still right, it is taken;
  otherwise the right song is loaded.
- **An edit** keeps the song that sounds. The core finds it in the new list: when its start was told and Segno's current
  item is the same song, that is ours; otherwise the copy of the song nearest to our old index. When it was removed: if
  Segno was told of it, Segno's current item starts, with cause `resume`; if not, what now stands at our index. An empty
  list ends playback like the end of the queue.
- **At the end of the queue**, `live` keeps the last song as the shown one, and with it the colour. It lets go when the
  DJ's first song is confirmed or sounds here, 10 s later in any case, when a view that **still shows the finished
  queue** has `endOfQueue: null` (no DJ is coming), or when the user starts something else. The DJ queue's own view also
  has `endOfQueue: null`, before any sound, and does not count (§7.9.12, REQ-PLY-10).

### 4.6 Plays Segno could not see

- `plays` keeps two numbers per play: how long it was **heard** here, without seeks, and how much of that Segno was
  **told**. Segno counts from the first confirmed write of the start to the last confirmed write; the write that starts
  the next song tells it the rest. A song ended by a grant or a `stop` has no such write: Segno credits up to `renewMs` +
  2 s itself (§7.9.13).
- The limit is Segno's: half the song or 4 minutes; 90 % for songs of 30 s or less. **A play that reached it here but not
  at Segno goes to the outbox**, once. So a start that Segno heard of too late is not lost, and neither is one that ended
  with a pause or by quitting during an outage.
- It is judged when the write that leaves the song is answered, 10 s after leaving at the latest, and at quit. A pause and
  going on with the same item is one play, as it is at Segno.
- **A crash must not cost it.** While no write has got through for `renewMs` + 10 s, a play that reaches the limit is
  written to disk at once, marked as unfinished. It is not sent before it is over: Segno may still see it live, and it does
  not compare what it sees with earlier uploads, so it would count twice. The mark goes when the song is over, the entry
  goes when Segno saw the play after all, and what a new start finds unfinished is over.
  **Known limit:** a long song that is resumed partway and also loses its connection can count twice.
- `startedAt` is the moment the song began here, so that Segno's own 30 s comparison finds a double even when the answer
  to a write was lost.

## 5. Controls

- **Where a press goes**: the state of §4.1 decides. In `Playing` it carries out Pause, Next, Previous, Seek and a picked
  song itself. In `Starting` the table in §4.2 applies. In every other state they are commands. Play is always a
  command.
- **One lane for what goes to Segno**, in the order pressed. A press waits for the answer of the one before it, at most
  2 s, then it goes out anyway. It ends after 10 s (REQ-CON-06).
- **Command ids** are made per press. If the connection breaks before an answer, the call is repeated once with the same
  id (the only case that reuses one), but not when a newer press went out meanwhile (REQ-CON-05).
- **Pause after a press that has no answer yet** marks that press as unwanted, so a late grant is ended (§4.2 rule 5).
  It also goes out as a command. When the unwanted press is answered with `sent`, another device was started by it after
  the Pause: Pause is sent once more.
- **An answer** is one of `play_here` (a grant, §4.2), `sent` (wait for the result) or `applied`. `command.done`
  and `command.failed` may come before the answer; they are kept until it is there.
- **Play on a finished queue** is `switch` to the same queue with `index: 0` (§7.7), one command. Previous and a seek there are dropped: Segno
  would take the queue up again at its last song.
- **A seek for another device** is shown at once. Its place stands until a newer view, a refusal, or 10 s.
- **The answer to the write that ends a lease** goes into the live view. The push event about it can be later, and the old
  view still says that this computer plays.
- **What an app offers** comes as `Facts` with every live view: Next, Previous and the seek bar, the device the music is
  on its way to, and the one that was lost. No app works these out itself.
- **A press Segno refuses** (`empty_queue`, `end_of_queue`, `device_offline` and the others of §2.3) becomes a notice
  that says why. What is known to be impossible is not offered (§8).
- **Edits** carry the expected songs as guards. On `index_mismatch` the new list is taken, and an insert, a removal or a
  move is made once more for it (`Edit::again`): an insert at the gap where it was dropped, as long as one neighbour is
  still there, a removal or a move with the songs that were meant, also when one of them is in the list twice. What cannot
  be found for certain is reported as not done (REQ-CON-10). An addition without a live queue makes an empty one (`new`)
  and is sent again. It does not start music (REQ-P-05).
- **Additions keep their order** (REQ-CON-13). Segno takes songs, not albums or playlists, so the core reads those:
  `Songs::Album`, `Disc` and `Playlist`. An app presses at once with what the user chose and reads nothing itself. An
  addition that has to be read waits in `Adding`, and so does every later one, also a single song. The answers may come in
  any order. The first one goes out when its songs are known, and the next one after Segno's answer to it, so each has its
  own 10 s. Its place is found with `Edit::again` from the list that the user saw to the newest one. Without a song after
  it, a place is the end and stays the end. A failed read is `Notice::NotAdded` with its reason, and names the first
  addition that was still to be read. It is no answer to a press of the player. What is given up because the user went on
  (`new`, a load, a switch, sleep, sign-out) says nothing. Other presses do not wait for additions.
- Shown state is always Segno's. A press only adds a "waiting" mark to its control.

### 5.1 What becomes of a press

`Client::press` gives each press a number, a `PressId`, and exactly one `Update::Pressed` with it says what became of it
(REQ-CON-14). An app that shows a press before Segno has it drops its own picture then. It needs no clock for that.

| Outcome | When |
|---|---|
| `Done` | The live view shows it |
| `GivenUp` | Nobody waits for it any more: a newer press replaced it, the queue it was for is gone, a Pause came first, the computer slept, the user signed out. Segno may have carried it out all the same |
| `Failed` | A notice in the same step says why |

Segno's answer decides what `Done` waits for, not the kind of press:

| Answer | `Done` |
|---|---|
| `applied` | The view has the queue of the answer, in that version or a newer one |
| `play_here` | The same, and the start still goes on here. One that ends before is `Failed` when a notice said why, else `GivenUp` |
| `sent` | `command.done`. The view of the change comes before it (§7.9.9), so only a new connection still waits for its first one |

- What this computer carries out itself while it plays is `Done` at once: Pause, Next, Previous, a seek and a jump.
  Writing it to Segno is not part of the press. Before the first sound no view shows it. One that comes before the queue
  is read is `Done` when the start takes it up. A jump that waits for the queue to be read again is `Done` when the
  player goes to that song. When the start or the music ends first, they are `GivenUp`.
- A Pause while the music is still moving here from another device goes to Segno, and the answer decides.
- A start here that a newer one replaces before the view shows it is `GivenUp`.
- A view that has not come 10 s after that is not waited for any longer: Segno did carry the press out.
- The id goes with the press from one place to the next: `Held` and `Adding`, the lane's `Entry`, the holder's `Deed`,
  `Answered`. An edit made again for a new list keeps it, and so does the Play that follows a jump in a paused queue.
  Presses that the core adds itself have none.
- Outcomes are the last effects of a step, after its `ShowLive` and its notices.
- The driver keeps the ids that are open. When the machine fails they all get `GivenUp`. After each step it also looks for
  an id that the machine no longer knows. That would be a mistake: it is logged, and gets `GivenUp` too. The random runs
  check that it never happens.

## 6. The player

```rust
trait Player {
    fn send(&self, command: Command);   // never blocks
}
enum Command { Load { current: Item, next: Option<Item>, at_ms, fades_in, why: Why }, SetNext(Option<Item>),
               Seek { ms }, Stop, FadeOut, Volume { level, muted } }
enum Why { Pressed, PlayOn { from }, Asked { from }, GoesOn }
struct Item { start: StartId, media: Arc<dyn Media>, gain_db: f64 }
enum Event { Sounding(StartId), Place { start, ms }, Waiting(StartId), NextIs(Option<StartId>), Advanced { from, to },
             Ended(StartId), Failed { start, ms, reason }, Busy(StartId) }
```

- `segno-player-mpv` runs libmpv on one thread of its own and turns its events into the list above. All knowledge of
  mpv's playlist entries and event order stays inside.
- **The core brings the bytes.** The machine names only song, file type, start id and gain; the driver attaches the `Media`,
  which opens the song at a byte offset and reads. `Media::suffix` says what kind of file it is, for a player that picks its
  decoder by that; Segno may not know it. mpv gets the bytes through its stream callbacks, not as a web address. So all
  network rules exist once: the token, certificates and redirects (REQ-SEC-01, 03). mpv never sees the token.
- **A stream that breaks off** is opened again at the same byte, only if the file is still the same one (`If-Range`, §6.2;
  an answer other than 206 is refused). It is tried four times within about 5 s, which the player's buffer covers. mpv
  does not notice. If that fails, the player reports `Failed` with the place (REQ-SND-04).
- **Joins**: the next song gets no start position, not even 0: libmpv takes that as a seek and throws away what the
  output has not played yet. Its gain is a filter of its own, as `volume-gain` works on the end of the song before too.
  A test into a file shows neither, because a file holds nothing back; the test with the silent output does.
- **Read ahead**: whole songs, up to 256 MB, and with them the next one, so an outage is not heard at once. mpv has to be
  told, because by itself it does so only for its own network streams.
- **No start in the last 2 s of a song**: it could be over before it is heard.
- **Gain** is worked out by the core (§7.9.15) when an item is made and set per file, so it holds from the first sample
  and never changes (REQ-SND-03). Volume is separate and belongs to this computer.
- **For the core, a pause empties the player.** It ends the lease (§7.9.4), and going on is a new grant with a new load. A
  pressed Pause is `FadeOut`, everything else `Stop`. Both are silent from that moment: nothing about the fade comes back.
- **The paused song stays open** (REQ-SND-10), and only the player knows. After `FadeOut` libmpv is paused, at silence, for
  10 minutes. A `Load` of the same song with the same gain seeks in it to the place of that `Load`, which is in memory.
  The level and the output come back when libmpv is there. Everything else loads as always: another song or gain, the
  beginning, a sound output that is gone, a place that takes over 0.3 s. `Stop` lets go of the song, so the core sends it
  at sleep and sign-out also when nothing plays.
- **The fades** (REQ-SND-08). Down: libmpv's `volume-gain` in steps, because that also reaches what the output has not
  played yet; a filter comes too late for it. Up: a filter on the song (`Load` with `fades_in`), exact from the first
  sample, where a gain would start late. A seek takes the filter away, as it is silent before its beginning. The gain
  goes back only when libmpv has ended the song. Only the song that libmpv is at fades: when it has turned to the next one
  already, a late fade would let that be heard, so it stops at once. During the fade `keep-open` holds the song at its
  end: libmpv has read it 0.2 to 0.4 s before that is heard, and would then take no command. `Stop` ends a fade-out at once;
  `Load` waits for the rest of it, until about 0.2 s after the Pause, because a cut would click.
- **Silence is noticed.** `Failed` with no output, a place that stands still for 5 s while playing, and the end of the player's
  thread all count as `Failed`: the grant ends through `Leaving`, with a notice. Reading a stream has a time limit. **A song
  or place that is still loading** gets 10 s, like a first start, and its time stands still until it is heard. After that the
  notice says that the song did not start, not that there is no sound output.
- **A player that also plays other things can refuse a start** (REQ-PLY-16). `Load` says why the song starts: somebody pressed
  it here, another device moved the music here, another device or Segno started something, or this computer is the player
  already. A start keeps its reason, also for the songs after a damaged one, until Segno has confirmed it; a press here in
  between (not Pause) makes it one of this computer. `Busy` in place of `Sounding` refuses a start from elsewhere with
  `cannot_play`, also when Segno has yet to confirm it, and pauses any other. It is no fault, so there is no notice, and no
  other song is tried. `segno-player-mpv` plays nothing else and ignores the reason.
- The scripted player of the random runs (`segno-client/tests/random`) can start late, never start, fail, be busy, or end at
  any chosen moment.

## 7. Library, covers and files

- **Lists come from Segno**, in Segno's order, with ETags, and are read whole (at most 500 albums a call). There is no
  database and no copy of the library: sorting, progress and Best New stay Segno's (REQ-P-03).
- **A long list shows its beginning first** (albums and artists). A page that has nothing of it yet asks for the first 120
  (`albums_start`), shows them, and then reads the list whole, which takes their place like any later read. When the list
  changed between two of its pages, the core reads it once more. News do not end a read on its way; another one follows
  it. When the rest fails, the beginning stays, and the app asks again after 5 s.
- An answer is kept in memory while a page may return to it. Only covers are kept on disk.
- **Freshness**: `library.changed`, `resume.*`, `userdata.updated` and, for Recently Played, `live.updated` say what
  changed. Only what a visible page needs is read again. The ETags of album lists leave out resume points (§2.7), so an
  unchanged list can have old ones: the core puts in the points that `resume.*` told since. After a `resync` it asks for
  these lists without an ETag. Recently Played is always read without one. The app compares old and new rows
  and changes only the difference (REQ-BRW-10): only it knows which lists are on screen.
- **The songs of the live queue** are read when it has one nobody has read yet, also while another device plays. Moving
  and removing need no read. When songs come to a queue that is known, only those are read (`GET /songs?ids=`, §5.2, at
  most 100). Another queue, and more songs than that, are read whole (`GET /queues/{id}?include=songs`). So is every
  queue of a Segno 0.41.0 or older, which answers the first with 404; that is remembered until the next connection.
- **The list of earlier queues** is read after a start and a new connection, and after `queue.*` events and `resync`,
  with an ETag and at most twice a second. The events cannot fill it, because they lack the runs that the titles come
  from (§11.2). The app gets every new list and shows the last one without waiting.
- **Covers** are files, named by cover id, size and Segno's cover version, with a size limit; the least recently used go
  first, at the next start, so no file goes while a page uses it. A file the app cannot decode is fetched again. The core delivers encoded images, the app decodes them away from the UI thread.
  Segno's sizes and that version are kept in the cache too: after a start covers on this computer show without an answer,
  and every new connection reads them again. The app asks the core which size it gets and has no list of its own.
- **Window colours** (§6.9) travel on albums, artists and playlists when Segno computes them, and `Library::window_colors`
  reads `GET /covers/{id}/window-colors` with ETag caching for covers outside a payload, returning `None` when a cover has
  none or when an older Segno does not serve them. No app here uses them yet, so the binding does not have them.
- **Waveforms** (REQ-BRW-13) are for a seek bar, so an app asks for that of the playing song and the next one. While Segno
  computes one (`pending`, §6.6), the reading waits inside the core. It asks again when `media.ready` names the song,
  after every `library.changed` and `resync`, and with every `ReadPageAgain` of a new connection. `media.ready` alone is
  not enough: it does not come for a song that Segno cannot decode. When such a question gets no answer, the next one
  comes after 10 s at the latest. A sign-out ends the waiting. The last 200 are kept
  in memory until the library has another generation or events were missed. No app here shows them yet, so the binding
  does not have them.
- **Device id** at sign-in: the install id. Segno then finds this computer's entry again after an update, a new sign-in
  or a reinstall that kept the settings. Only when Segno refuses it, because another account has it (§3.1), the id is
  `<install id>-<hash of the user name>`.
- **Files** (settings of the core, install id, outbox) are JSON, written to a new file and renamed. The outbox is per
  server (`server.id`) and account, and keeps at most 500 plays of the last 14 days (§9.2). An upload that fails is
  tried again by itself while online, first after 2 s, then after twice the time, at most 10 minutes. When Segno itself
  rejects an upload (`invalid_request`, `payload_too_large`), smaller ones find the play it is about, and a play rejected
  three times by itself is given up; an outage never counts as a rejection. A file that another program holds on
  Windows is tried again for a third of a second at most. A file that could not be read is set aside before the next one
  is written, and an unreadable play in the outbox costs only itself. The token is never in a file.

## 8. The border between core and app

```rust
let (client, updates) = Client::start(http, account, clock, |tell| player);
let id = client.press(Press::Next);         // never blocks; `Update::Pressed` has the same id
let page = client.library().album(id).await; // reads for pages; dropped, they end
updates.next().await                        // the next Update
```

- **Out**: `Connection`, `Versions`, `Live` (queue, song, place, devices, modes), `Colour`,
  `Songs`, `Rated`, `Volume`, `ReadPageAgain`, `Notice`, `Pressed`. A large part is shared, not copied, and an `Update`
  carries only the parts that changed.
- **In**: `Press`, one entry per thing a user can do with the live queue, and a call each for stars, volume and colour.
- Everything that crosses is a plain struct or enum of numbers, text and lists. No type of tokio, the network library or
  libmpv appears. Reads are the one thing besides commands and updates: they answer with plain data too, and binding
  generators can carry them over.
- **As JSON**, for an app that hands the data on, such as to a web page: with the cargo feature `serialize`, the live view,
  songs, albums, artists, playlists, DJs, pages and waveforms can be written, under the names of the contract. It is no copy of
  Segno's answer: what the core does not read is missing, and a value it does not know has become its harmless reading.
  What the core makes itself (search results, the start of a list, earlier queues) has its own fields, written in the same way.
  Commands, their answers and what `Update` adds to the live view (the place, `Here`, the facts) are left out: the contract has no
  names for them, or no app needs them.
- `Live` says where a control acts. Whether Next leads anywhere follows from the queue, its modes and `next_station`.
- **Notices** are kinds with their data (`DidNotRespond { device }`), not sentences. The app has the words.
- `Player`, `Secrets` and `Clock` are traits (REQ-LIB-03). The core brings a ready `Clock`. The network needs no trait:
  the machine is tested without one, and the rest against a server on a real socket. The core has threads and connections
  of its own, so it works on while the app's main thread waits for `quit`. A failure of the secret store is an answer, not a fallback.

**Versions.** There are two numbers. The apps share one, in the `Cargo.toml` of the workspace; the player and the binding
have it too, because they are parts of the apps. A release of the apps has the tag `v<version>`.

`segno-client` has its own, in `segno-client/Cargo.toml`, so that another project can use the core at a fixed version:

```toml
segno-client = { git = "https://github.com/segno-app/segno-desktop", tag = "segno-client-v0.4.0" }
```

- It goes up with a change to `segno-client/` that others should get: at the latest with the next release of the apps, if
  anything in that folder has changed since its last tag. Comments and tests alone don't count.
- While it begins with 0: the middle number goes up when a user of the core has to change code, or when the core needs a
  newer Segno; the last one for everything else.
- The commit that raises it, on `main`, gets the tag `segno-client-v<version>`. A tag never moves. It has no release page:
  the list of releases shows the apps only.

## 9. Segno for Linux

- **gtk4-rs with libadwaita-rs**, templates in Blueprint, no extra application framework. Data flows one way: an update
  changes GObject models, the widgets are bound to those, and a click sends a command.
- `app` (start, single instance, quit) · `window` (navigation, queue column, player bar) · `pages` · `widgets` (each
  with its reason, REQ-P-01) · `theme` · `desktop` (MPRIS, Secret Service, suspend, inhibit, network changes).
- **Words**: those of a page are in `linux/ui/*.blp` or in its file in `linux/src/pages`, those that several pages use in
  `linux/src/words.rs`. The apps are in English only; there are no translations.
- The updates come over a channel into GTK's main loop. Nothing in the UI waits for the core.
- **Lists** use `GtkListView` over models that are changed by the core's differences, so rows keep
  selection, focus and scroll position.
- **Own names for a development build** (REQ-QLT-05): application id, folders and secret entry come from one place. It
  signs in only to this computer and to the hosts in `SEGNO_APP_TEST_SERVERS`, so a server in daily use is refused.
- **The end of the session** (REQ-DSK-04): logout, shutdown, SIGTERM, SIGINT and SIGHUP all call `client.quit(2.5 s)`,
  which blocks until `Done(Quit)`.

### 9.1 The album colour, from Segno to the pixel

1. A page tells the core what it shows, with the cover and palette it already holds: `client.showing(..)`. That is all a
   page does about colour.
2. `colour` picks the owner: the page's own album, artist or playlist, else the playing album, else Segno's fallback. A
   palette nobody has read yet it asks for by the cover's id; meanwhile the old colour stays. A palette that arrives for
   something no longer wanted is dropped.
3. The core publishes one `Colour`: the palette and the cover for the backdrop. The same owner again publishes nothing.
4. `linux/src/theme` is the only code that receives it. It changes the window's named colours at
   once, and the backdrop fades as soon as it is drawn, off the UI thread. It does not wait for a cover that Segno still
   has to send: that comes into the backdrop with a second fade.
5. Widgets use GNOME's named colours and `theme`'s few own ones. `scripts/check` fails on a colour value or an accent
   assignment outside `theme`.

High contrast and reduced motion are handled in `theme` too, once.

The three accent variables reach every stock control except links, which need a rule of their own.
Writing them in every frame costs under 1 ms. A fade changes the whole window, which takes about 50 ms per frame without
a graphics card, so on a virtual machine without one a fade of 0.6 s has about 12 steps. The first scroll after a start
has one pause of 0.1 to 0.3 s there, while the software graphics driver compiles a shader.

So `desktop/graphics.rs` looks for a graphics card before GTK starts, and chooses GTK's plain `cairo` renderer when only
the processor would draw. A virtual card says itself whether it has 3D. In doubt, and when `GSK_RENDERER` is set, GTK
chooses. Without a card this brings Home in less than half the time, with about a third of the memory and of the processor time
for resizing Albums. The pages look the same, and a fade has as many frames. GNOME turns
animations off without a graphics card, so there the colour changes at once.

GTK keeps over a hundred rows of tiles ready around the view. `widgets/grid.rs` gives tiles only to the rows near it and
fills them right after GTK's layout, in the same frame. Changing the window's width then costs about 26 ms per frame with
1,500 albums, and about 90 ms where the number of columns changes, which is GTK exchanging its rows.

### 9.2 Movement

`widgets/moving.rs` leads from one state to the next (REQ-MOV-01). It takes the picture of itself as render nodes, carries
out the change at once, and then draws the old picture fading out over the live new page. A cover that both show is drawn
on top, between its two places; its target is looked up while drawing, because only then is the new page laid out. There
is one around the pages (whose movement waits for the frame that brings the new accent, because that styles the whole
window and takes long), one around pages and Now Playing, and small ones around words and lists that change with the song.
When the queue column comes or goes, the page is laid out once for its final width and its covers glide there; libadwaita
moves the column itself.

`widgets/cover.rs` decides how a cover arrives, `queue.rs` moves its rows by drawing them with an offset, and the rest is
CSS. In debug builds `SEGNO_APP_SLOW=10` makes the movements ten times as long.

### 9.3 The end of the session

GNOME ends an app in two ways, and in both the app has to hold on until `Done(Quit)`:

- **Logout**: no signal comes. GTK ends the application by itself within 0.1 s, and an inhibitor does not stop it. The
  handler of `shutdown` therefore waits, blocking, for `Done(Quit)`.
- **Shutdown and `SIGTERM`**: the display goes away 0.4 s after the signal, and GTK then ends the process at once. The
  signal's handler therefore waits, blocking, and does not return to GTK before `Done(Quit)`.

The core runs on its own threads, so it works on while the main thread waits. The wait ends after 2.5 s in any case.

## 10. Segno for Windows

- C# with WinUI 3 (Windows App SDK), unpackaged, with .NET, the SDK, the core and libmpv beside `Segno.exe`.
- **The binding.** `segno-client-ffi` (uniffi) holds the core and the player in one DLL. Its C# is generated by
  `build-core.ps1`. `Core/Music.cs` keeps what the core said last, and turns clicks into presses. It has no rules.
- **Threads.** The core calls its one listener on a thread of its own; every update is posted to the UI thread. Presses
  never block. Only `sleep` and `quit` wait, because Windows waits for them too.
- **One sign-in, one window.** Signing out, a revoked token and a new sign-in end the core, drop every update that still
  comes, and make a new window. Nothing has to be reset.
- **Known limit: a closed window stays in memory**, about 45 MB for each sign-out, until the app quits. .NET's heap shows no
  root for it: the references are on WinUI's side. Taking off all handlers and clearing the window's content does not
  free it.
- **The end of the session.** `WM_ENDSESSION` and a suspend end or pause the core before the message returns. An upgrade
  and the uninstaller run `Segno.exe --quit`, which comes back once the running app has ended.
- **Pages** keep their data in the history. A change in the library marks all of them; each reads again when it is shown.

## 11. Errors, logs and security

- **Segno's error codes** become one enum in `http`; no other code looks at a status number.
- **A panic in the machine** is caught by the driver, logged with its place, and ends playback with a notice. The driver
  stops the player and starts a new machine and connection. The new machine finds the lease of this computer in the first
  view and gives it back, as with every lease nobody here knows. After the third time it stays unreachable.
- **The log** has one line per event and effect of the machine with their ids (lease, command, song start). With it, a
  problem can be replayed as a test. It goes to the journal.
- **The token** is a type that prints as `***` and can only be turned into a header by `http`, for the signed-in origin.
- **TLS** is checked against the system's certificates for requests, push and streams, by the same code.

## 12. How it is tested

| Layer | What | How |
|---|---|---|
| Machine, by case | every timing case of playing here, following, taking over and handing over | events in, effects compared |
| Machine, by chance | two clients, the stand-in for Segno, a scripted player and a network that delays, loses and repeats; thousands of random runs, each with a seed that replays it | the rules below hold in every run |
| Services | requests, push, files | a local test server, real sockets and files |
| Player | FLAC and Opus without a missing or extra sample, MP3 and AAC to the end, seeking, broken streams | real libmpv into a file, samples compared |
| Contract | the machine tests' main sequences against the real Segno | a test server, so the fake cannot drift from Segno |
| App | models, theme, words; on the Mac also pages | the check of each system. Pages on Linux and Windows have no automatic test: look at them, or take pictures of a development build |

The stand-in for Segno answers single cases from a script. For the random runs it knows only leases, their expiry and
return, routing and transfer, versions and play counting. Everything else is tested against the real Segno.

What must hold in every random run:

1. Two devices sound at the same time for one confirming call at most, and for `renewMs` at most when push is down.
2. When the network works again and the user does nothing, Segno and this computer agree on song, place and state.
3. After the last press is Pause, it becomes silent and stays silent.
4. No play is counted twice, and none that reached the limit is lost.
5. Nothing starts to sound without a press or a command from Segno.
6. Whatever sounds has a lease and heartbeats, except in an outage.

## 13. Main choices and their reasons

| Id | Choice | Instead of | Why |
|---|---|---|---|
| A-1 | Pure machine with effects | async code with shared state | there the hard bugs are interleavings of awaits; here every interleaving is an order of events a test can write down |
| A-2 | One driver task | an actor per module | one order of events, one log, one replay |
| A-3 | Writes from a difference (ledger) | a queue of writes plus repair code | an outage, a lost write and a conflict become one case |
| A-4 | The player is empty while following | a paused copy of the followed song | nothing to keep in step; a start costs a moment more |
| A-5 | Song-start ids on everything | comparing the current song or time | a late event can never hit the wrong song, also when a song repeats |
| A-6 | The core reads the streams | mpv's own network code | one place for token, certificates and broken streams, on every system |
| A-7 | No local library | a database filled by the change feed | desktop is always online; Segno's order and progress rules are not copied |
| A-8 | Plain gtk4-rs with Blueprint | Relm4 | the core already owns the state; a second state model would sit between it and GTK |
| A-9 | Plain data at the border, and the binding in a crate of its own | types of the core's libraries at the border | every language can use it, and Segno for Linux, which is Rust, needs no binding |
| A-10 | tokio, reqwest and rustls in the core | the desktop's own network libraries | the same behaviour on Linux and Windows |

## 14. Segno for Mac

The Mac app (REQ-MAC-01 to 12) is SwiftUI, with AppKit where SwiftUI has no such part, on the same core as the others.

```
 mac/                Swift package, macOS 26, Swift 6 mode
   Sources/SegnoClient   the generated binding, a module of its own with its C part SegnoClientFFI, not committed
   Sources/SegnoApp      the app: Core/ (below), views, theme, Mac parts
   scripts/              build-libmpv, build-core, build-app, check-bundle, check, check-live
 segno-client-ffi + segno-player-mpv, one dylib beside libmpv.2.dylib in Contents/Frameworks
```

- **A module of its own** for the binding, because its names (`Album`, `Section`, `Live`) are common words. It
  is not called `SegnoCore`: the binding has a class of that name, which would hide the module.
- **`Core/Music`** is the counterpart of `Core/Music.cs`: `@MainActor @Observable`, it keeps what the core said last and
  turns clicks into presses. It has no rules. The core calls its one listener on a thread of its own; every update goes
  to the main actor in the order it came, through one stream.
- **Core types in the views.** The views take the core's `Album`, `Artist`, `Song`, `Queue` and `Place` directly. There are no
  copies of them in Swift.
- **What the app has of its own**: layout maths, the words of its pages, page memory, keyboard and drag code, with their
  tests. Everything about Segno and playback, the covers on disk and the choice of the album colour are the core's.
- **The album colour** (REQ-COL-01, 04): a page calls `showing`; `Theme` alone receives `Colour` and fades it.
  `mac/scripts/check` has the same rule as `scripts/check` has for Linux.
- **Sleep** (REQ-DSK-06): the app calls `sleep` with a limit while `NSWorkspace` announces the sleep, which waits for it;
  on waking it calls `woke`. **Quit** answers `terminateLater`, runs `quit` off the main thread and then
  replies, so logging out and shutting down wait for it too.
- **One sign-in, one session.** As on Windows, signing out or a revoked token ends the core and drops every update that
  still comes.
- **The network.** `NWPathMonitor` calls `woke` when the network returns, so the core reconnects at once (REQ-SES-06).
- **The local network** (REQ-MAC-12). macOS refuses the first connection while it still asks the user. A sign-in without an
  answer therefore opens an `NWConnection` to the address: its path says `localNetworkDenied`, and it becomes satisfied
  once the user allows it (Apple's TN3179). macOS gives an open question and a refusal the same reason. A connection to a
  name does not say it, so the app looks the name up first and connects to the numbers. A name that ends in ".local" is
  not even looked up until the user has answered; until then the page says that the server is not found yet, and the
  system's own lookup tells when no computer has the name. Closing the window ends the wait.
- **Names** (REQ-MAC-02, REQ-QLT-05): one build setting gives the shown name, bundle id, executable name, folders, Keychain
  service, drag types and what `Segno-Device` says. "Segno" and "Segno Dev" are its two values. The development
  build signs in only to test servers, as on Linux (section 9).
- **Silent runs** register no remote commands and publish no Now Playing. macOS gives the media keys to the app that
  published last, so a test run would take them from the app the user listens to.
- **Signing.** `build-app` signs ad hoc, unless it is told an identity (README, Segno for Mac). An ad-hoc signature changes
  with every build, so macOS asks for the local network again each time; one from a certificate of your own does not. `Info.plist` says why the app uses the
  local network. App Transport Security does not cover the core's own connections.
- **The token** is in the login keychain, since the data protection keychain needs an entitlement a locally signed app does
  not get. Neither signature belongs to a team, so the Keychain knows an app by its exact build: macOS asks for the keychain
  password when a new build first reads the token that an older one kept. Each sign-in writes an entry of its own, and the
  others go only after that, so an old one is never in the way. They are deleted with `SecKeychainItemDelete`:
  `SecItemDelete` refuses an entry that another build made (-25244).
  Only a certificate from Apple puts all builds into one team for the
  Keychain (`partitionIdForProcess` in Apple's `clientid.cpp`). The free one, "Apple Development", would do. It has to be
  renewed about once a year, and everybody who gets the app can read the e-mail address in it. So signing stays as it is.
- **Logging**: one file. The app writes through the binding's `write_log` into the core's log.
- **libmpv** is an LGPL build of our own with pinned versions and gapless patches (`mac/scripts/build-libmpv`), with the
  filters `volume` and `aresample` for the core's gain and `afade` for Resume. One patch is for mpv itself, `patches/mpv`: libmpv closes
  an output that fetches its samples itself (CoreAudio, WASAPI, PipeWire) before the last ones are played. Its libraries
  (`libmpv.2`, `libgraphite2.3`) go beside the core's. A core whose engine does not start still tells Segno that it can
  play, so `check-bundle` starts the engine from inside the built app.

At the Mac's audio output, joins in FLAC, MP3, AAC, Opus and Vorbis, also mixed, have every sample of the single decode,
and the gain changes at the join. A song started in its middle may come out one sample longer. `std::time::Instant` stands
still while a Mac sleeps, so the core reads `CLOCK_MONOTONIC` there, which does not.
