import AppKit
import Observation
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// What the player shows of the live queue, and what its buttons ask for.
@MainActor
final class PlayerTests {
  private let asked = Notes()
  private let waits = TestWaits()
  private let core: FakeCore
  private let music: Music
  private var ear: (any Listener)?

  init() throws {
    let core = FakeCore(asked.note)
    var ear: (any Listener)?
    self.core = core
    music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      wait: waits.wait,
      start: { listener in
        ear = listener
        return core
      }, signedOut: { _ in })
    self.ear = ear
  }

  /// Returns when all have been taken.
  private func say(_ updates: Update...) async throws {
    let before = music.changes
    for update in updates + [.readPageAgain] { ear?.update(update: update) }
    try #require(try await eventually { music.changes > before })
  }

  private func said(_ press: Press) -> String { "\(press)" }

  private func place(_ ms: UInt64, running: Bool = true) -> Place {
    Place(positionMs: ms, at: 0, running: running, durationMs: 200_000)
  }

  /// Another device plays the queue, or is where Play would go.
  private func onPixel(_ state: QueueState, online: Bool = true, station: String? = nil) -> Live {
    var live = Live.sample(state: state, holder: state == .playing ? "pixel" : nil, station: station)
    live.playTargetId = "pixel"
    live.devices[1].online = online
    live.place = place(101_000, running: state == .playing)
    return live
  }

  private func here(_ index: UInt32, _ ms: UInt64, playing: Bool = true) -> Here {
    Here(index: index, songId: "s\(index + 1)", place: place(ms, running: playing), playing: playing, gain: nil)
  }

  // MARK: The place

  /// The pages show the queue, but not where the song is: a word about that alone does not draw them again.
  @Test func aPlaceIsNoNewsForThePages() async throws {
    var live = Live.sample(state: .playing, here: here(1, 10_000), holder: "mac")
    try await say(.live(live: live))
    let isDrawnAgain = Notes()
    withObservationTracking {
      _ = (music.current, music.plays, music.output, music.playingPlaylistID, music.now)
    } onChange: {
      isDrawnAgain.note("again")
    }
    live.here?.place = place(150_000)
    live.place = place(149_000)
    try await say(.live(live: live))
    #expect(music.position.ms == 150_000 && isDrawnAgain.all.isEmpty)
    live.here = here(2, 0)
    try await say(.live(live: live))
    #expect(!isDrawnAgain.all.isEmpty)
  }

  /// Also of a single song in the queue, whose album was not left anywhere (design guide §6).
  @Test func whereTheQueueIsPaused() async throws {
    var live = onPixel(.paused)
    try await say(.live(live: live))
    #expect(music.pausedAt == LeftAt(songID: "s2", positionMs: 101_000, durationMs: 200_000))
    live.here = here(1, 90_000, playing: false)
    try await say(.live(live: live))
    #expect(music.pausedAt?.positionMs == 90_000)
    // Not yet begun, or playing.
    live.here = here(1, 0, playing: false)
    try await say(.live(live: live))
    #expect(music.pausedAt == nil)
    try await say(.live(live: onPixel(.playing)))
    #expect(music.pausedAt == nil)
    // At its end it is not paused, whether a DJ follows or not.
    for station in [nil, "calm"] {
      live = onPixel(.stopped)
      live.queue?.finished = true
      live.place = place(200_000, running: false)
      live.nextStation = station
      try await say(.live(live: live))
      #expect(music.pausedAt == nil)
    }
  }

  /// Nor does an edit of the queue. Only its own album draws a page again, not each song of it.
  @Test func anEditIsNoNewsForThePages() async throws {
    var live = Live.sample(state: .playing, here: here(1, 10_000), holder: "mac")
    live.queue?.albumIds = ["al1", "al2", "al2"]
    try await say(.live(live: live))
    let (page, song) = (Notes(), Notes())
    withObservationTracking {
      _ = (music.currentAlbumID, music.plays, music.playingGlyph, music.playingPlaylistID)
      _ = (music.playingArtistID, music.isNowPlaying(.sample("al2")))
    } onChange: {
      page.note("again")
    }
    withObservationTracking {
      _ = music.current
    } onChange: {
      song.note("again")
    }
    live.queue?.items.append("s4")
    live.queue?.albumIds.append("al3")
    try await say(.live(live: live))
    #expect(music.live?.queue?.items.count == 4 && page.all.isEmpty && song.all.isEmpty)
    live.here = here(2, 0)
    try await say(.live(live: live))
    #expect(page.all.isEmpty && !song.all.isEmpty)
    live.here = here(0, 0)
    try await say(.live(live: live))
    #expect(!page.all.isEmpty)
  }

  /// Segno's view may say that it runs here before there is any sound. It would jump back when the song starts.
  @Test func aSongThatIsStartingStands() async throws {
    var live = Live.sample(state: .playing, holder: "mac")
    live.place = place(60_000)
    try await say(.live(live: live))
    core.time.withLock { $0 = 700 }
    #expect(music.position.ms == 60_000)
    live.here = here(1, 60_000)
    live.here?.place.at = 700
    try await say(.live(live: live))
    core.time.withLock { $0 = 1_700 }
    #expect(music.position.ms == 61_000)
  }

  /// One press for a drag, at its end, and none for a song that is gone.
  @Test func aDragIsOnePress() async throws {
    var live = onPixel(.playing)
    try await say(.live(live: live))
    var drag = SeekDrag(entry: try #require(music.now?.entry), part: 0.1)
    drag.part = 0.25
    #expect(asked.all.isEmpty)
    music.seek(drag)
    #expect(asked.all == [said(.seek(positionMs: 50_000))])
    // There at once, and from then on where the core says.
    #expect(music.position.ms == 50_000 && music.position.place.running)
    live.place = place(50_400)
    try await say(.live(live: live))
    #expect(music.position.ms == 50_400)

    live.queue?.currentIndex = 2
    live.queue?.now?.songId = "s3"
    try await say(.live(live: live))
    music.seek(drag)
    #expect(asked.all.count == 1)
  }

  /// REQ-DSK-06: after a sleep the place is right at once.
  @Test func wakingUpLooksAtThePlace() async throws {
    try await say(.live(live: .sample(state: .playing, here: here(1, 10_000), holder: "mac")))
    music.position.seen(true)
    let looks = music.position.looks
    core.time.withLock { $0 = 60_000 }
    music.woke()
    #expect(music.position.seconds == 70 && music.position.looks > looks && asked.all.contains("woke"))
  }

  /// VoiceOver's step up goes on in the song.
  @Test func theSpokenSeek() async throws {
    try await say(.live(live: onPixel(.paused)))
    music.seek(.increment)
    music.seek(.decrement)
    music.seek(.decrement)
    #expect(asked.all == [111_000, 101_000, 91_000].map { said(.seek(positionMs: $0)) })
  }

  // MARK: The song

  /// This Mac is ahead of Segno's view while it changes the song.
  @Test func theSongThatPlaysHere() async throws {
    var live = Live.sample(state: .playing, here: here(1, 0), holder: "mac")
    try await say(.songs(songs: ["s1", "s2", "s3"].map { .sample($0) }, missing: []), .live(live: live))
    #expect(music.now?.entry == QueueEntry(queueID: "q", index: 1, songID: "s2"))
    live.here = here(2, 0)
    try await say(.live(live: live))
    #expect(music.now?.title == "Song s3" && music.now?.entry.index == 2)
    // It was taken out of the queue, and plays on for a moment.
    live.here?.index = nil
    try await say(.live(live: live))
    #expect(music.now?.title == "Song s3" && music.now?.entry.index == nil)
  }

  /// §7.7: a queue that ran out stands at its first song, and Play starts it again. The core does that.
  @Test func aQueueThatIsOver() async throws {
    var live = Live.sample(state: .stopped)
    live.queue?.finished = true
    live.queue?.currentIndex = 2
    (live.canGoBack, live.canGoNext) = (false, false)
    live.place = place(200_000, running: false)
    try await say(.live(live: live), .songs(songs: ["s1", "s2", "s3"].map { .sample($0) }, missing: []))
    #expect(music.now?.entry == QueueEntry(queueID: "q", index: 0, songID: "s1"))
    #expect(music.position.ms == 0 && music.position.place.durationMs == 202_000)
    #expect(music.queue.rows.songs.count == 3 && music.queue.current == nil)
    #expect(!music.showsPause && !music.canGoBack && !music.canGoNext)
    // Segno still stands in the last song, so a seek would go there.
    #expect(!music.canSeek)
    music.seek(to: 50_000)
    music.seek(.increment)
    music.seek(SeekDrag(entry: try #require(music.now?.entry), part: 0.5))
    #expect(asked.all.isEmpty && music.position.ms == 0)
    music.playOrPause()
    #expect(asked.all == [said(.play)])
    // A DJ goes on: the last song stays until then (REQ-PLY-10).
    live.nextStation = "liked"
    try await say(.live(live: live))
    #expect(music.now?.entry.songID == "s2")
  }

  /// While a DJ takes the album that was heard out of the queue, the song may be in no list for a moment.
  @Test func theAlbumOfTheSongThatPlaysHere() {
    let on = OnNow()
    var live = Live.sample(state: .playing, here: here(1, 0), holder: "mac", station: "liked")
    live.queue?.items = ["s2", "s3", "s4"]
    live.queue?.albumIds = ["al2", "al3", "al3"]
    live.here?.index = 0
    on.follow(live, ownDevice: "mac")
    #expect(on.song == OnNow.Song(songID: "s2", albumID: "al2") && on.albumID == "al2")
    // Of two that are alike, the one that plays.
    live.queue?.items = ["s2", "s2", "s4"]
    live.here?.index = 1
    on.follow(live, ownDevice: "mac")
    #expect(on.albumID == "al3")
    // Not in the list at all.
    live.queue?.items = ["s4", "s5", "s6"]
    live.here?.index = nil
    on.follow(live, ownDevice: "mac")
    #expect(on.albumID == "al2")
    live.queue?.now = nil
    on.follow(live, ownDevice: "mac")
    #expect(on.song?.songID == "s2" && on.albumID == nil)
  }

  /// The library may have lost its first song meanwhile.
  @Test func aQueueThatIsOverWithoutItsFirstSong() async throws {
    var live = Live.sample(state: .stopped)
    live.queue?.finished = true
    try await say(.live(live: live), .songs(songs: ["s2", "s3"].map { .sample($0) }, missing: []))
    #expect(music.now?.entry == QueueEntry(queueID: "q", index: 1, songID: "s2"))
    #expect(music.position.place.durationMs == 202_000)
  }

  /// What is known to be impossible is not offered (REQ-CON-11). The core knows it (REQ-PLY-14).
  @Test func whatTheCoreOffers() async throws {
    #expect(!music.canGoNext && !music.canGoBack && !music.canSeek)
    var live = Live.sample(state: .playing, here: here(1, 0), holder: "mac")
    try await say(.live(live: live))
    #expect(music.canGoNext && music.canGoBack && music.canSeek)
    live.canGoNext = false
    try await say(.live(live: live))
    #expect(!music.canGoNext && music.canGoBack && music.canSeek)
  }

  // MARK: Another device

  /// REQ-CON-03, REQ-CON-08
  @Test func anotherDevicePlays() async throws {
    try await say(.live(live: onPixel(.playing)))
    #expect(music.elsewhere == Elsewhere(name: "Pixel 9", kind: .phone, state: .playing))
    #expect(music.elsewhere?.words == "Playing on Pixel 9" && music.interruption == nil && music.showsPause)
    #expect(music.position.place.running)
    music.playOrPause()
    music.next()
    music.previous()
    #expect(asked.all == [.pause, .next, .previous].map(said))

    try await say(.live(live: onPixel(.paused)))
    #expect(music.elsewhere?.words == "Paused on Pixel 9" && !music.showsPause)
  }

  /// REQ-CON-09: first it is only gone, and may play on. Then Segno has given it up.
  @Test func aDeviceIsLost() async throws {
    var live = onPixel(.playing, online: false)
    try await say(.live(live: live))
    #expect(music.elsewhere?.state == .offline && music.interruption == "Pixel 9 is offline")
    // Play still works, and nothing runs that nobody knows of.
    #expect(!music.showsPause && !music.position.place.running)

    live = onPixel(.paused, online: false)
    live.playTargetId = nil
    live.lost = LastPlayer(deviceId: "pixel", deviceName: "Pixel 9", kind: .phone, online: false, dropped: true)
    try await say(.live(live: live))
    #expect(music.interruption == "Pixel 9 is offline · stopped at 1:41")
    #expect(music.elsewhere == Elsewhere(name: "Pixel 9", kind: .phone, state: .offline))
    music.playOrPause()
    #expect(asked.all == [said(.play)])

    // It is back, but the music did not come with it.
    live.lost?.online = true
    try await say(.live(live: live))
    #expect(music.interruption == "Pixel 9 lost connection · stopped at 1:41")
    // This Mac is ahead of Segno's view.
    live.here = here(1, 101_000)
    try await say(.live(live: live))
    #expect(music.interruption == nil && music.elsewhere == nil)
  }

  /// REQ-CON-08
  @Test func playOn() async throws {
    try await say(.live(live: .sample(state: .playing, here: here(1, 0), holder: "mac")))
    #expect(music.players.map(\.id) == ["mac", "pixel"])
    #expect(music.isOwn(music.players[0]) && !music.isOwn(music.players[1]))
    music.move(to: music.players[1])
    #expect(asked.all == [said(.transfer(deviceId: "pixel"))])
  }

  /// The last press.
  private var press: PressID { PressID(core.presses.withLock(\.count)) }

  /// REQ-CON-14: whatever the outcome is, the buttons come back.
  @Test func aResultEndsTheWait() async throws {
    let live = Live.sample(state: .playing, here: here(1, 0), holder: "mac", station: "liked")
    try await say(.live(live: live))
    for outcome in [Outcome.done, .givenUp, .failed] {
      music.choose(station("calm", "Calm"))
      try await say(.pressed(id: press + 1, outcome: outcome), .notice(notice: .segnoDidNotAnswer))
      #expect(music.player.startsStation == "calm", "this was about something else")
      try await say(.pressed(id: press, outcome: outcome))
      #expect(music.player.startsStation == nil)

      music.dislikeAlbum()
      try await say(.notice(notice: .segnoDidNotAnswer))
      #expect(!music.canSkipAlbum)
      try await say(.pressed(id: press, outcome: outcome))
      #expect(music.canSkipAlbum)
    }
    // Another queue, or none, is not that DJ.
    music.choose(station("calm", "Calm"))
    music.start(.new)
    #expect(music.player.startsStation == nil)
    // Nor does the first of two end the wait for the second.
    music.choose(station("calm", "Calm"))
    let first = press
    music.choose(station("party", "Party"))
    try await say(.pressed(id: first, outcome: .givenUp))
    #expect(music.player.startsStation == "party")
  }

  @Test func aSeekThatIsGivenUpGoesBack() async throws {
    var live = Live.sample(state: .paused)
    live.place = place(30_000, running: false)
    live.canGoBack = true
    try await say(.live(live: live))
    music.next()
    music.seek(to: 60_000)
    music.seek(to: 90_000)
    // Next failed, and the first seek gave way to the second.
    try await say(.pressed(id: press - 2, outcome: .failed), .pressed(id: press - 1, outcome: .givenUp))
    #expect(music.position.place.positionMs == 90_000)
    try await say(.pressed(id: press, outcome: .givenUp))
    #expect(music.position.place.positionMs == 30_000)
  }

  /// Nobody clears them while the window is closed, so they go by themselves.
  @Test func messagesGoWithoutAWindow() async throws {
    func reads() -> Int { waits.all.filter { $0 == Music.readingTime }.count }
    try await say(.live(live: .sample(state: .playing, here: here(1, 0), holder: "mac", station: "liked")))
    music.say("one")
    try #require(try await eventually { reads() == 1 })
    music.say("two")
    #expect(try await eventually { reads() == 1 } && music.said?.words == "two")
    waits.pass(Music.readingTime)
    #expect(try await eventually { music.said == nil })

    music.dislikeAlbum()
    ear?.update(update: .notice(notice: .disliked(albumId: "al2")))
    try #require(try await eventually { music.player.disliked != nil && reads() == 1 })
    waits.pass(Music.readingTime)
    #expect(try await eventually { music.player.disliked == nil })
  }

  // MARK: Volume

  /// While a level is dragged, the core's word on the one before does not pull it back.
  @Test func theVolumeStaysWhereItIsPut() async throws {
    try await say(.volume(level: 0.5, muted: false))
    #expect(music.player.volume == 0.5)
    music.setVolume(0.6)
    music.setVolume(0.7)
    try await say(.volume(level: 0.6, muted: false))
    #expect(music.player.volume == 0.7)
    try await say(.volume(level: 0.7, muted: false))
    try await say(.volume(level: 0.3, muted: false))
    #expect(music.player.volume == 0.3)

    music.toggleMute()
    #expect(music.player.isMuted && music.player.volume == 0.3)
    // Moved, it is heard again.
    music.setVolume(1.2)
    #expect(!music.player.isMuted && music.player.volume == 1)
    #expect(asked.all == ["volume 0.6", "volume 0.7", "volume 0.3 muted", "volume 1.0"])
  }

  /// REQ-QUE-06: this Mac's volume says nothing about another device.
  @Test func noVolumeForAnotherDevice() async throws {
    try await say(.live(live: .sample(state: .playing, here: here(1, 0), holder: "mac")))
    #expect(music.hasVolume)
    try await say(.live(live: onPixel(.playing)))
    #expect(!music.hasVolume)
  }

  @Test func volumeSteps() {
    #expect(VolumeStep.up(from: 0.42) == 0.5 && VolumeStep.up(from: 0.95) == 1 && VolumeStep.up(from: 1) == 1)
    #expect(VolumeStep.down(from: 0.42) == 0.3 && VolumeStep.down(from: 0.05) == 0 && VolumeStep.down(from: 0) == 0)
    #expect(SpeakerGlyph.name(volume: 0.2, isMuted: false) == "speaker.wave.1.fill")
    #expect(SpeakerGlyph.name(volume: 0.5, isMuted: false) == "speaker.wave.2.fill")
    #expect(SpeakerGlyph.name(volume: 1, isMuted: false) == "speaker.wave.3.fill")
    #expect(SpeakerGlyph.name(volume: 1, isMuted: true) == "speaker.slash.fill")
  }

  // MARK: The DJs

  private func station(_ id: String, _ name: String) -> Station {
    Station(id: id, name: name, summary: "", description: "", icon: "heart", albumCount: 3)
  }

  /// §10.1: a DJ is started, or gone on with. The one that plays plays on.
  @Test func choosingADJ() async throws {
    core.library.withLock { $0.stations = [station("liked", "Liked"), station("calm", "Calm")] }
    try await say(.live(live: .sample(state: .playing, holder: "mac")))
    #expect(!asked.all.contains("stations") && DJButton.words(station: nil) == "DJ")
    let calm = station("calm", "Calm")
    music.choose(calm)
    #expect(music.stationID == "calm" && music.player.startsStation == "calm")
    #expect(asked.all == [said(.load(what: .station(id: "calm"), index: 0, positionMs: 0))])

    // A damaged song on the way does not end the wait.
    ear?.update(update: .notice(notice: .skipped(title: "Hydra")))
    #expect(try await eventually { music.said?.words == Words.of(.skipped(title: "Hydra")) })
    #expect(music.player.startsStation == "calm")

    // Its name is learned, wherever it was started.
    try await say(
      .live(live: .sample(state: .playing, holder: "mac", station: "calm")), .pressed(id: press, outcome: .done))
    #expect(music.player.startsStation == nil)
    #expect(try await eventually { music.stationName("calm") == "Calm" })
    #expect(DJButton.words(station: "Calm") == "DJ, Calm")
    try await say(.live(live: .sample(state: .paused, station: "calm")))
    #expect(asked.all.filter { $0 == "stations" }.count == 1)

    music.choose(calm)
    #expect(asked.all.last == said(.load(what: .station(id: "calm"), index: 0, positionMs: 0)))
    try await say(.live(live: .sample(state: .playing, holder: "mac", station: "calm")))
    let count = asked.all.count
    music.choose(calm)
    #expect(asked.all.count == count)

    // With nothing queued there is nothing to go on with, to skip or to dislike.
    var live = Live.sample(state: .paused, station: "calm")
    live.queue?.items = []
    live.queue?.now = nil
    try await say(.live(live: live))
    #expect(!music.canSkipAlbum && !music.canDislike)
    music.choose(calm)
    #expect(asked.all.last == said(.load(what: .station(id: "calm"), index: 0, positionMs: 0)))
  }

  /// Pressed twice, it would skip the next album too.
  @Test func skipAlbumWaitsForItsAnswer() async throws {
    var live = Live.sample(state: .playing, here: here(1, 0), holder: "mac")
    try await say(.live(live: live))
    #expect(!music.canSkipAlbum && !music.canDislike)
    live.queue?.station = "liked"
    try await say(.live(live: live))
    #expect(music.canSkipAlbum && music.canDislike)
    music.skipAlbum()
    music.skipAlbum()
    music.dislikeAlbum()
    // The song goes on, and that is no answer.
    try await say(.live(live: live))
    #expect(!music.canSkipAlbum && !music.canDislike && asked.all.filter { $0 != "stations" } == [said(.skipAlbum)])
    try await say(.pressed(id: press, outcome: .done))
    #expect(music.canSkipAlbum && music.canDislike)
  }

  /// REQ-QUE-07: once Segno has taken a dislike, it can be undone.
  @Test func aDislike() async throws {
    core.library.withLock { $0.stations = [station("liked", "Liked")] }
    var live = Live.sample(state: .playing, here: here(1, 0), holder: "mac", station: "liked")
    live.queue?.now?.albumName = "Hydra"
    try await say(.live(live: live))
    #expect(try await eventually { music.stationName("liked") == "Liked" })
    music.dislikeAlbum()
    music.dislikeAlbum()
    #expect(asked.all.filter { $0 == said(.dislike(albumId: "al2")) }.count == 1)
    try await say(.live(live: live))
    #expect(music.player.disliked == nil)
    // Another app's dislike has its message there.
    try await say(.notice(notice: .disliked(albumId: "al7")))
    #expect(music.player.disliked == nil)

    try await say(.notice(notice: .disliked(albumId: "al2")))
    let dislike = try #require(music.player.disliked)
    #expect(dislike.words == "Hydra won't play on Liked")
    // The skip that the dislike itself made does not end its message, but the next song does.
    live.queue?.items = ["s1", "s9"]
    live.queue?.albumIds = ["al1", "al9"]
    live.queue?.now = Now(
      songId: "s9", title: "", artistName: "", artistId: nil, albumId: "al9", albumName: "", year: nil, cover: nil,
      durationMs: 0, albumRating: 0)
    live.here = Here(index: 1, songId: "s9", place: place(0), playing: true, gain: nil)
    try await say(.live(live: live))
    #expect(music.player.disliked == dislike)
    live.here = here(0, 0)
    live.queue?.currentIndex = 0
    live.queue?.now?.songId = "s1"
    try await say(.live(live: live))
    #expect(music.player.disliked == nil)

    // Edit > Undo works after that too.
    music.undo(dislike)
    #expect(try await eventually { asked.all.last == "undo al2 on liked" })
    #expect(music.said == nil)
    core.library.withLock { $0.error = .NoAnswer }
    music.undo(dislike)
    #expect(try await eventually { music.said != nil })
  }

  /// Undo ends the message at once. Stars that could not be set are another matter, and end nothing.
  @Test func whatEndsADislikesMessage() async throws {
    try await say(.live(live: .sample(state: .playing, here: here(1, 0), holder: "mac", station: "liked")))
    music.dislikeAlbum()
    ear?.update(update: .notice(notice: .notRated))
    #expect(try await eventually { music.said != nil })
    #expect(!music.canSkipAlbum)
    try await say(.notice(notice: .disliked(albumId: "al2")))
    let dislike = try #require(music.player.disliked)
    music.undo(dislike)
    #expect(music.player.disliked == nil)
  }

  @Test func aDislikeThatIsRefusedSaysOnlyThat() async throws {
    try await say(.live(live: .sample(state: .playing, here: here(1, 0), holder: "mac", station: "liked")))
    music.dislikeAlbum()
    try await say(.notice(notice: .segnoDidNotAnswer), .pressed(id: press, outcome: .failed))
    #expect(music.said != nil && music.player.disliked == nil && music.canSkipAlbum)
  }

  // MARK: Shuffle, Repeat and what comes next

  /// REQ-QUE-10: each press asks for the mode after the queue's own.
  @Test func shuffleAndRepeat() async throws {
    var live = Live.sample(state: .playing)
    try await say(.live(live: live))
    #expect(music.hasModes && !music.shuffles && music.repeats == .off)
    music.toggleShuffle()
    music.nextRepeat()
    live.queue?.shuffle = true
    live.queue?.repeat = .all
    try await say(.live(live: live))
    #expect(music.shuffles && music.repeats == .all)
    music.toggleShuffle()
    music.nextRepeat()
    live.queue?.repeat = .one
    try await say(.live(live: live))
    music.nextRepeat()
    #expect(
      asked.all
        == [.shuffle(on: true), .repeat(mode: .all), .shuffle(on: false), .repeat(mode: .one), .repeat(mode: .off)]
        .map(said))
  }

  /// REQ-QUE-07
  @Test func aDJHasNeitherShuffleNorRepeat() async throws {
    #expect(!music.hasModes)
    var live = Live.sample(state: .playing, station: "liked")
    live.queue?.shuffle = true
    live.queue?.repeat = .all
    try await say(.live(live: live))
    #expect(!music.hasModes && !music.shuffles && music.repeats == .off)
  }

  /// It is loaded ahead, so that Now Playing changes in one fade.
  @Test func theNextAlbumsCover() async throws {
    func cover(_ id: String) -> Cover { Cover(id: id, generated: false) }
    let songs = [("s1", "one"), ("s2", "two"), ("s3", "two")].map { id, name in
      var song = Song.sample(id)
      song.cover = cover(name)
      return song
    }
    var live = Live.sample(state: .playing)
    live.queue?.now?.cover = cover("two")
    try await say(.songs(songs: songs, missing: []), .live(live: live))
    #expect(music.nextCover == nil)
    // The last song, and then the first one again.
    live.queue?.currentIndex = 2
    live.queue?.now?.songId = "s3"
    live.queue?.repeat = .all
    try await say(.live(live: live))
    #expect(music.nextCover == cover("one"))
    live.queue?.repeat = .one
    try await say(.live(live: live))
    #expect(music.nextCover == nil)
    live.queue?.repeat = .off
    live.queue?.currentIndex = 0
    live.queue?.now?.songId = "s1"
    live.queue?.now?.cover = cover("one")
    try await say(.live(live: live))
    #expect(music.nextCover == cover("two"))
  }

  // MARK: The capsule

  /// Both ends of the capsule are concentric.
  @Test func theCapsulesSizes() {
    #expect(CapsuleLayout.pillHeight / 2 + CapsuleLayout(hasPill: true).trailing == CapsuleLayout.height / 2)
    #expect(CapsuleLayout.lineTop + CapsuleLayout.lineHeight + 1 == CapsuleLayout.seekTop)
    #expect(LibraryView.least.width >= CapsuleLayout.width + 2 * 12)
    let wing = CapsuleGlyph.wing
    #expect(wing.ink(isHovered: false, isHighContrast: true) == 0.56)
    #expect(wing.ink(isHovered: true, isHighContrast: true) == 0.94)
    #expect(CapsuleGlyph.side.ink(isHovered: true, isHighContrast: true) == 0.98)
  }

  /// So nothing beside Play moves when the music starts or pauses, and the row keeps its layout (design guide §12).
  @Test func playKeepsItsWidth() throws {
    let widths = try [AlbumPlay.fromStart, .pause, .goOn].map { play in
      let button = PlayButton(title: play.title, glyph: play.glyph, help: "", action: {}, items: { Text("") })
      return try #require(ImageRenderer(content: button.environment(music.theme)).nsImage?.size.width)
    }
    #expect(widths[0] > 80 && Set(widths).count == 1)
  }

  @Test func theDevicePill() throws {
    for name in ["Pixel 9", "A Very Long Device Name Indeed"] {
      for state in [Elsewhere.State.playing, .paused, .offline] {
        let pill = DevicePill(device: Elsewhere(name: name, kind: .phone, state: state)).environment(music.theme)
        let size = try #require(ImageRenderer(content: pill).nsImage?.size)
        #expect(size.height == 30 && size.width <= CapsuleLayout.pillMaxWidth)
      }
    }
  }

  /// The artist is there whole or not at all.
  @Test func theSongsLine() throws {
    func width(_ artist: String, in space: CGFloat? = nil) throws -> CGFloat {
      let renderer = ImageRenderer(content: SongLine(title: "Far Beyond Metal", artist: artist))
      renderer.proposedSize = ProposedViewSize(width: space ?? 1_000, height: nil)
      return try #require(renderer.nsImage?.size.width)
    }
    let (full, title) = (try width("Strapping Young Lad"), try width(""))
    #expect(full > title + 40)
    #expect(try width("Strapping Young Lad", in: full - 1) == title)
    #expect(try width("Strapping Young Lad", in: full) == full)
  }

  /// Space is typed into text, and plays or pauses everywhere else.
  @Test func spaceInText() {
    #expect(!TextKeys.space(in: nil))
    let text = NSTextView()
    text.string = "So What"
    text.setSelectedRange(NSRange(location: 2, length: 0))
    #expect(TextKeys.space(in: text) && text.string == "So  What")
    text.isEditable = false
    #expect(!TextKeys.space(in: text) && text.string == "So  What")
  }

  @Test func spacePlaysOnlyOutsideText() async throws {
    try await say(.live(live: .sample(state: .paused)))
    let text = NSTextView()
    music.space(in: text)
    #expect(text.string == " " && asked.all.isEmpty)
    music.space(in: nil)
    #expect(asked.all == [said(.play)])
  }
}
