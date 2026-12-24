import AppKit
import MediaPlayer
import SegnoClient
import Synchronization
import Testing

@testable import SegnoApp

/// REQ-MAC-05: what macOS's Now Playing is told, and what its keys do.
@MainActor
final class MediaTests {
  private struct Told {
    let info: [String: Any]?
    let state: MPNowPlayingPlaybackState

    var title: String? { info?[MPMediaItemPropertyTitle] as? String }
    var seconds: Double? { info?[MPNowPlayingInfoPropertyElapsedPlaybackTime] as? Double }
    var rate: Double? { info?[MPNowPlayingInfoPropertyPlaybackRate] as? Double }
    var artwork: MPMediaItemArtwork? { info?[MPMediaItemPropertyArtwork] as? MPMediaItemArtwork }
  }

  private final class Ear: Sendable {
    let listener = Mutex<(any Listener)?>(nil)
    func say(_ update: Update) { listener.withLock { $0 }?.update(update: update) }
  }

  private let asked = Notes()
  private let core: FakeCore
  private let model: AppModel
  private let ear = Ear()
  private let folder = TestFolder()
  private var told: [Told] = []
  private var pressed: [MediaCenter.Command: (Double?) -> Void] = [:]
  private var works: [MediaCenter.Command: Bool] = [:]
  private let waits = TestWaits()
  private var center: MediaCenter?

  init() async throws {
    core = FakeCore(asked.note)
    let segno = Segno(
      signIn: { address, user, _ in
        Session(
          address: address, token: "secret-token", serverId: "s", serverName: "Server", userId: "u", userName: user,
          deviceId: "mac")
      }, signOut: { _, _ in true },
      start: { [core, ear] _, _, listener in
        ear.listener.withLock { $0 = listener }
        return core
      })
    model = AppModel(
      names: Names(bundle: nil), settings: try folder.settings(), segno: segno,
      tokens: Tokens(read: { _ in nil }, write: { _, _ in }, keepOnly: { _ in }))
    await model.signIn(server: "http://localhost:7440", user: "alice", password: "p")
    center = MediaCenter(
      model,
      system: .init(
        show: { [unowned self] in told.append(Told(info: $0, state: $1)) },
        listen: { [unowned self] in pressed[$0] = $1 }, enable: { [unowned self] in works[$0] = $1 }),
      wait: waits.wait)
  }

  private func until(_ holds: () -> Bool) async throws { try #require(try await eventually(holds)) }

  /// Returns when the app has taken it, and macOS has been told.
  private func say(_ live: Live) async throws {
    let before = try #require(model.music).changes
    for update in [Update.live(live: live), .readPageAgain] { ear.say(update) }
    try await until { model.music?.changes != before }
    try await until { center?.card == model.music?.mediaCard }
    try await Task.sleep(for: .milliseconds(20))
  }

  private func clock(_ ms: UInt64) { core.time.withLock { $0 = ms } }

  private func live(_ song: UInt32, _ ms: UInt64, at: UInt64 = 0, playing: Bool = true, cover: String? = nil) -> Live {
    let id = "s\(song + 1)"
    var live = Live.sample(
      state: playing ? .playing : .paused,
      here: Here(
        index: song, songId: id, place: Place(positionMs: ms, at: at, running: playing, durationMs: 200_000),
        playing: playing, gain: nil), holder: "mac")
    live.queue?.currentIndex = song
    live.queue?.now = Now(
      songId: id, title: "Title \(id)", artistName: "Epica", artistId: nil, albumId: "al", albumName: "Omega",
      year: nil,
      cover: cover.map { Cover(id: $0, generated: false) }, durationMs: 200_000, albumRating: 0)
    return live
  }

  private func onPixel(_ state: QueueState, _ ms: UInt64 = 0, at: UInt64 = 0) -> Live {
    var live = live(1, 0)
    (live.here, live.playTargetId) = (nil, "pixel")
    live.queue?.state = state
    live.queue?.holderId = state == .playing ? "pixel" : nil
    live.place = Place(positionMs: ms, at: at, running: state == .playing, durationMs: 200_000)
    return live
  }

  // MARK: What macOS shows

  @Test func theSongIsShown() async throws {
    try await say(live(0, 12_500))
    let last = try #require(told.last)
    #expect(last.state == .playing && last.rate == 1 && last.seconds == 12.5)
    #expect(last.info?[MPMediaItemPropertyArtist] as? String == "Epica")
    #expect(last.info?[MPMediaItemPropertyAlbumTitle] as? String == "Omega")
    #expect(last.info?[MPMediaItemPropertyPlaybackDuration] as? Double == 200)
    #expect(last.title == "Title s1")
    // Neither the token nor an address to read something from.
    let all = "\(told.compactMap(\.info))"
    #expect(!all.contains("secret") && !all.contains("http") && !all.contains("7440"))
  }

  /// The time is right whenever something happens, and macOS is not told each second.
  @Test func theTimeRunsByItself() async throws {
    try await say(live(0, 0))
    let first = told.count
    for second in 1...5 {
      clock(UInt64(second) * 1_000)
      model.music?.position.look()
      try await say(live(0, 0))
    }
    #expect(told.count == first)
    clock(6_000)
    try await say(live(0, 6_000, at: 6_000, playing: false))
    #expect(told.last?.seconds == 6 && told.last?.rate == 0 && told.last?.state == .paused)
    clock(60_000)
    try await say(live(0, 6_000, at: 59_800))
    #expect(told.last?.seconds == 6.2 && told.last?.rate == 1 && told.last?.state == .playing)
    try await say(live(0, 90_000, at: 60_000))
    #expect(told.last?.seconds == 90)
    try await say(live(1, 0, at: 60_000))
    #expect(told.last?.seconds == 0 && told.last?.title == "Title s2")
    clock(70_000)
    try await say(onPixel(.playing, 9_000, at: 60_000))
    #expect(told.last?.seconds == 19)
    #expect(told.count == first + 5)
  }

  /// Another player may be the one that is heard, and macOS gives the keys to whoever says that it plays.
  @Test func onlyWhatPlaysHereSaysThatItPlays() async throws {
    try await say(onPixel(.playing, 9_000))
    #expect(told.last?.title == "Title s2" && told.last?.state == .paused && told.last?.rate == 0)
    var starting = onPixel(.playing)
    starting.queue?.holderId = "mac"
    try await say(starting)
    try await say(onPixel(.paused))
    #expect(told.allSatisfy { $0.state != .playing })
    try await say(live(1, 0))
    #expect(told.last?.state == .playing)
  }

  /// One read for all songs of an album, pauses and seeks.
  @Test func thePictureIsReadOnce() async throws {
    let file = folder.url.appending(path: "cover.jpg")
    try writePicture(40, to: file)
    core.library.withLock { $0.cover = file.path }
    try await say(live(0, 0, cover: "one"))
    try await until { told.last?.artwork != nil }
    let picture = told.last?.artwork
    try await say(live(0, 9_000, playing: false, cover: "one"))
    try await say(live(1, 0, cover: "one"))
    #expect(told.last?.artwork === picture && told.last?.title == "Title s2")
    #expect(asked.all.filter { $0.hasPrefix("cover") } == ["cover one 472"])
    // As macOS asks for it, away from the main thread.
    nonisolated(unsafe) let asks = picture
    let size = await Task.detached { asks?.image(at: CGSize(width: 40, height: 40))?.size }.value
    #expect(size?.width == 40)

    let before = told.count
    try await say(live(2, 0, cover: "two"))
    // The old picture is not the new song's.
    #expect(told[before].artwork == nil)
    try await until { told.last?.artwork != nil }
    #expect(told.last?.artwork !== picture)
    try await say(live(2, 0))
    #expect(told.last?.artwork == nil)
  }

  /// Read before the next song came, and there after it.
  @Test func aLatePictureIsNotTheNextSongs() async throws {
    let file = folder.url.appending(path: "cover.jpg")
    try writePicture(40, to: file)
    core.library.withLock { ($0.cover, $0.coversTake) = (file.path, .milliseconds(150)) }
    try await say(live(0, 0, cover: "one"))
    core.library.withLock { $0.cover = nil }
    try await say(live(1, 0, cover: "two"))
    try await Task.sleep(for: .milliseconds(250))
    #expect(told.last?.title == "Title s2" && told.last?.artwork == nil)
  }

  /// Once by itself, then with the next change.
  @Test func aPictureThatWasNotThereIsReadAgain() async throws {
    try await say(live(0, 0, cover: "one"))
    try await until { waits.all == [MediaCenter.pauseBeforeRetry] }
    let file = folder.url.appending(path: "cover.jpg")
    try writePicture(40, to: file)
    core.library.withLock { $0.cover = file.path }
    waits.pass(MediaCenter.pauseBeforeRetry)
    try await until { told.last?.artwork != nil }
  }

  @Test func aPictureThatIsStillNotThereIsReadWithTheNextChange() async throws {
    try await say(live(0, 0, cover: "one"))
    try await until { waits.all == [MediaCenter.pauseBeforeRetry] }
    waits.pass(MediaCenter.pauseBeforeRetry)
    try await until { core.library.withLock(\.coversAsked) == 2 }
    try await Task.sleep(for: .milliseconds(20))
    #expect(waits.all.isEmpty && core.library.withLock(\.coversAsked) == 2)
    let file = folder.url.appending(path: "cover.jpg")
    try writePicture(40, to: file)
    core.library.withLock { $0.cover = file.path }
    try await say(live(0, 5_000, cover: "one"))
    try await until { told.last?.artwork != nil }
  }

  /// The song has changed while it waited, and is back: only the new reading counts.
  @Test func aRetryOfAnEarlierSongChangesNothing() async throws {
    try await say(live(0, 0, cover: "one"))
    try await until { waits.all == [MediaCenter.pauseBeforeRetry] }
    let file = folder.url.appending(path: "cover.jpg")
    try writePicture(40, to: file)
    core.library.withLock { $0.cover = file.path }
    try await say(live(1, 0, cover: "two"))
    try await until { told.last?.artwork != nil }
    #expect(waits.all.isEmpty)
    let (before, asked) = (told.count, core.library.withLock(\.coversAsked))
    waits.pass(MediaCenter.pauseBeforeRetry)
    try await Task.sleep(for: .milliseconds(50))
    #expect(told.count == before && core.library.withLock(\.coversAsked) == asked)
    try await say(live(0, 0, cover: "one"))
    try await until { told.last?.artwork != nil }
    #expect(core.library.withLock(\.coversAsked) == asked + 1)
  }

  @Test func nothingIsShownWithoutASongNorAfterTheSignOutNorAtTheEnd() async throws {
    var empty = live(0, 0)
    (empty.queue, empty.here) = (nil, nil)
    try await say(empty)
    #expect(told.allSatisfy { $0.info == nil } && !works.values.contains(true))
    try await say(live(0, 0))
    #expect(told.last?.info != nil && works.values.contains(true))
    try await say(empty)
    #expect(told.last?.info == nil && told.last?.state == .stopped && !works.values.contains(true))

    try await say(live(0, 0))
    center?.end()
    #expect(told.last?.info == nil && told.last?.state == .stopped)
    // What still comes from the core meanwhile does not bring it back.
    ear.say(.live(live: live(1, 0)))
    try await until { model.music?.now?.title == "Title s2" }
    try await Task.sleep(for: .milliseconds(50))
    #expect(told.last?.info == nil)
  }

  @Test func theSignOutTakesTheSongAway() async throws {
    try await say(live(0, 0))
    await model.signOut()
    try await until { told.last?.info == nil && !works.values.contains(true) }
  }

  /// What the core says can be done is offered.
  @Test(arguments: [true, false]) func onlyWhatWorksIsOffered(canGoNext: Bool) async throws {
    var live = live(0, 0)
    (live.canGoNext, live.canGoBack) = (canGoNext, !canGoNext)
    try await say(live)
    #expect(works[\.togglePlayPauseCommand] == true && works[\.playCommand] == true && works[\.pauseCommand] == true)
    #expect(works[\.nextTrackCommand] == canGoNext && works[\.previousTrackCommand] == !canGoNext)
    #expect(works[\.changePlaybackPositionCommand] == !canGoNext)
    model.music?.take(.next)
    model.music?.take(.previous)
    model.music?.take(.seek(seconds: 95.5))
    let seek = Press.seek(positionMs: 95_500)
    #expect(asked.all.suffix(canGoNext ? 1 : 2) == (canGoNext ? ["next"] : ["previous", "\(seek)"]))
  }

  /// A song of unknown length has a Previous, but no place to go to.
  @Test func withoutALengthThereIsNoSeeking() async throws {
    var live = live(0, 0)
    live.here?.place.durationMs = 0
    live.queue?.now?.durationMs = 0
    try await say(live)
    #expect(works[\.previousTrackCommand] == true && works[\.changePlaybackPositionCommand] == false)
  }

  /// The song is this Mac's, but its sound waits for Segno.
  @Test func theTimeStandsWithTheSound() async throws {
    var live = live(0, 5_000)
    live.here?.place.running = false
    try await say(live)
    #expect(told.last?.state == .playing && told.last?.rate == 0 && told.last?.seconds == 5)
  }

  /// Another device that comes or goes is nothing to macOS.
  @Test func onlyAChangeIsTold() async throws {
    try await say(live(0, 0))
    let before = told.count
    var other = live(0, 0)
    other.devices.removeAll()
    try await say(other)
    #expect(model.music?.live?.devices.isEmpty == true && told.count == before)
  }

  // MARK: The keys

  /// What each key asks the core for.
  private func press(_ keys: MediaKey...) -> [String] {
    let before = asked.all.count
    for key in keys { model.music?.take(key) }
    return Array(asked.all.dropFirst(before))
  }

  /// What macOS sends reaches the core.
  @Test func eachCommandHasItsKey() async throws {
    try await say(onPixel(.playing, 5_000))
    let expected: [(MediaCenter.Command, Double?, [String])] = [
      (\.togglePlayPauseCommand, nil, ["pause"]), (\.pauseCommand, nil, [pauseHere]), (\.playCommand, nil, [here]),
      (\.nextTrackCommand, nil, ["next"]), (\.previousTrackCommand, nil, ["previous"]),
      (\.changePlaybackPositionCommand, 95.5, ["\(Press.seek(positionMs: 95_500))"]),
    ]
    #expect(pressed.count == expected.count)
    for (command, seconds, asks) in expected {
      let before = asked.all.count
      let press = try #require(pressed[command])
      press(seconds)
      #expect(Array(asked.all.dropFirst(before)) == asks)
    }
  }

  private let here = "\(Press.playHere)"
  private let pauseHere = "\(Press.pauseHere)"

  @Test func theKeysWhileThisMacPlays() async throws {
    try await say(live(0, 0))
    #expect(press(.toggle) == ["pause"] && press(.pause) == [pauseHere] && press(.play) == [])
    try await say(live(0, 0, playing: false))
    #expect(press(.pause) == [pauseHere] && press(.toggle) == ["play"] && press(.play) == [here])
  }

  /// The key acts on what is seen, a headphone's button on this Mac.
  @Test func theKeysWhileAnotherDevicePlays() async throws {
    try await say(onPixel(.playing))
    #expect(press(.toggle) == ["pause"] && press(.pause) == [pauseHere] && press(.play) == [here])
    #expect(press(.next, .previous) == ["next", "previous"])
    try await say(onPixel(.paused))
    #expect(press(.toggle) == ["play"] && press(.pause) == [pauseHere] && press(.play) == [here])
  }

  /// Segno has given this Mac the music, and the sound is about to come.
  @Test func playWhileItIsAboutToSound() async throws {
    var starting = onPixel(.playing)
    starting.queue?.holderId = "mac"
    try await say(starting)
    #expect(press(.play) == [])
  }

  /// A searched song whose album is still read when the Mac sleeps.
  @Test func aSongThatWaitsForItsAlbumIsTakenBackBySleep() async throws {
    try await say(onPixel(.paused))
    core.library.withLock { $0.takes = .milliseconds(100) }
    model.music?.play(song: .sample("s1"))
    model.music?.sleep()
    try await Task.sleep(for: .milliseconds(250))
    #expect(!asked.all.contains { $0.hasPrefix("load") } && asked.all.contains("sleep 2000"))
  }

  /// The headphones go meanwhile: the core gets the pause again after the song, which may start elsewhere only.
  @Test func aSongThatWaitsForItsAlbumDoesNotStartHereWithoutHeadphones() async throws {
    try await say(onPixel(.paused))
    core.library.withLock { $0.takes = .milliseconds(100) }
    let music = try #require(model.music)
    music.play(song: .sample("s1"))
    music.pauseHere()
    #expect(asked.all.last == pauseHere)
    try await until { asked.all.contains { $0.hasPrefix("load") } }
    #expect(asked.all.last == pauseHere && asked.all.dropLast().last?.hasPrefix("load") == true)
    // The next one is a new wish.
    music.play(song: .sample("s1"))
    try await until { asked.all.last?.hasPrefix("load") == true }
    try await Task.sleep(for: .milliseconds(50))
    #expect(asked.all.last?.hasPrefix("load") == true)
  }

  @Test func theKeysWhenTheQueueIsOver() async throws {
    var over = live(2, 0)
    (over.here, over.canGoNext, over.canGoBack) = (nil, false, false)
    over.queue?.finished = true
    over.queue?.state = .stopped
    over.queue?.holderId = nil
    over.playTargetId = "pixel"
    ear.say(.songs(songs: [.sample("s1"), .sample("s3")], missing: []))
    try await say(over)
    #expect(told.last?.title == "Song s1" && told.last?.seconds == 0 && told.last?.state == .paused)
    #expect(press(.pause) == [pauseHere] && press(.toggle) == [here] && press(.play) == [here])
    #expect(press(.next, .previous, .seek(seconds: 3)) == [])
    // The window's button leaves the place to Segno.
    model.music?.playOrPause()
    #expect(asked.all.last == "play")
    // It plays elsewhere by now.
    over.queue?.state = .playing
    over.queue?.holderId = "pixel"
    try await say(over)
    #expect(press(.toggle) == ["pause"])
  }

  @Test func theKeysWithNothingLoaded() async throws {
    #expect(press(.toggle, .play, .pause, .next, .previous, .seek(seconds: 3)) == [])
  }
}
