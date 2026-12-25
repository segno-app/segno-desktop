import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// What the pages get from the core, and what they ask of it (architecture §14).
@MainActor
final class MusicTests {
  private let asked = Notes()
  private let core: FakeCore
  private let music: Music
  private var ear: (any Listener)?
  /// What was waited for through `Music.wait`.
  private let waited = Notes()

  init() throws {
    let core = FakeCore(asked.note)
    var ear: (any Listener)?
    self.core = core
    let waited = waited
    music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      wait: { duration in
        // Not the time to read a message: `say` below sends one each time.
        if duration != Music.readingTime { waited.note("\(duration)") }
        try await Task.sleep(for: duration)
      },
      start: { listener in
        ear = listener
        return core
      }, signedOut: { _ in })
    self.ear = ear
  }

  /// Returns when all have been taken: a notice that comes after them is there.
  private func say(_ updates: Update...) async throws {
    for update in updates + [.notice(notice: .noOutput)] { ear?.update(update: update) }
    try #require(try await eventually { music.said != nil })
    if let said = music.said { music.heard(said) }
  }

  private func page(_ album: Album) -> AlbumPage { AlbumPage(album: album, songs: [.sample("s1"), .sample("s2")]) }

  /// REQ-BRW-09, REQ-BRW-10: a page keeps what it shows while it is read again, and when that fails.
  @Test func aFailedReadLeavesThePageAsItIs() async {
    core.library.withLock { $0.pages["al1"] = page(.sample("al1")) }
    await music.read(\.[album: "al1"]) { try await $0.album(id: "al1") }
    #expect(music.pages[album: "al1"].value?.songs.count == 2)

    core.library.withLock { $0.error = .NoAnswer }
    music.refresh()
    await music.read(\.[album: "al1"]) { try await $0.album(id: "al1") }
    #expect(music.pages[album: "al1"].value != nil && music.pages[album: "al1"].failure == nil)
    // So it is read again the next time.
    #expect(music.pages[album: "al1"].change != music.changes)

    await music.read(\.[album: "al2"]) { try await $0.album(id: "al2") }
    #expect(music.pages[album: "al2"].failure == Words.of(read: ReadError.NoAnswer))

    // Out of the library, and so off the page.
    core.library.withLock { $0.error = .Gone }
    await music.read(\.[album: "al1"]) { try await $0.album(id: "al1") }
    #expect(music.pages[album: "al1"].value == nil)
    #expect(music.pages[album: "al1"].failure == Words.of(read: ReadError.Gone))
  }

  /// A read that hangs over a reconnect ends with an old error, when another read is due already.
  @Test func anOldFailureIsNotShownWhenAnotherReadFollows() async throws {
    var calls = 0
    var release = [false, false]
    let probe = Color.clear.reads(\.allArtists) { _ in
      let call = calls
      calls += 1
      while !release[min(call, 1)] {
        try await Task.sleep(for: .milliseconds(5))
      }
      if call == 0 { throw ReadError.NoAnswer }
      return []
    }
    let host = NSHostingView(rootView: probe.environment(\.isInFront, true).environment(music))
    let window = NSWindow(
      contentRect: CGRect(x: 0, y: 0, width: 100, height: 100), styleMask: [], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    defer { window.close() }
    #expect(try await eventually { calls == 1 })
    try await say(.readPageAgain)
    release[0] = true
    #expect(try await eventually { calls == 2 })
    #expect(music.pages.allArtists.failure == nil)
    release[1] = true
    #expect(try await eventually { music.pages.allArtists.value != nil })
  }

  /// The same for the beginning of a long list (REQ-BRW-10).
  @Test func anOldFailureOfAStartIsNotShown() async throws {
    core.library.withLock { ($0.holdsStart, $0.startError) = (true, .NoAnswer) }
    let read = Task { await music.read(\.allArtists, start: ArtistGroup.start) { try await $0.artists() } }
    #expect(try await eventually { asked.all == ["artists start"] })
    music.refresh()
    core.library.withLock { $0.holdsStart = false }
    await read.value
    #expect(music.pages.allArtists.failure == nil)
  }

  /// REQ-BRW-09: a change while a page was being read is read as well.
  @Test func aChangeDuringAReadIsNotLost() async throws {
    core.library.withLock { ($0.pages["al1"], $0.takes) = (page(.sample("al1")), .milliseconds(100)) }
    let read = Task { await music.read(\.[album: "al1"]) { try await $0.album(id: "al1") } }
    #expect(try await eventually { asked.all.contains("album al1") })
    music.refresh()
    await read.value
    #expect(music.pages[album: "al1"].value != nil && music.pages[album: "al1"].change == 0 && music.changes == 1)
  }

  /// The user left the page: the answer of a cancelled read is not its failure.
  @Test func aCancelledReadSaysNothing() async throws {
    core.library.withLock { ($0.error, $0.takes) = (.NoAnswer, .milliseconds(50)) }
    let read = Task { await music.read(\.[album: "al1"]) { try await $0.album(id: "al1") } }
    #expect(try await eventually { !asked.all.isEmpty })
    read.cancel()
    await read.value
    #expect(music.pages[album: "al1"].failure == nil)
  }

  /// The stars of a press, or of another device, are newer than those of a page.
  @Test func starsAreTheLastOnes() async throws {
    let album = Album.sample("al1") { $0.userRating = 3 }
    #expect(music.rating(of: album) == 3)
    try await say(.rated(albumId: "al1", rating: 5))
    #expect(music.rating(of: album) == 5)
    music.rate(album, 0)
    #expect(asked.all == ["rate al1 5 to 0"])
    // Refused: the core gives the old ones back.
    try await say(.rated(albumId: "al1", rating: 0), .rated(albumId: "al1", rating: 5))
    #expect(music.rating(of: album) == 5)
    // After an outage the pages know better.
    try await say(.connection(connection: .reconnecting), .connection(connection: .online))
    #expect(music.rating(of: album) == 3)
  }

  @Test func presses() async throws {
    core.library.withLock { $0.pages["al1"] = page(.sample("al1")) }
    music.play(album: "al1", from: 3, at: 58_000)
    music.playNext(album: "al1")
    music.addToQueue(["s9"])
    music.pause()
    func said(_ press: Press) -> String { "\(press)" }
    #expect(
      asked.all == [
        said(.load(what: .album(id: "al1"), index: 3, positionMs: 58_000)), said(.playNext(songs: .album(id: "al1"))),
        said(.append(songs: .ids(ids: ["s9"]))), said(.pause),
      ])
  }

  /// REQ-BRW-04, REQ-P-05
  @Test func theButtonAndTheSongsOfAnAlbum() {
    func said(_ press: Press) -> String { "\(press)" }
    func load(_ index: UInt32, _ ms: UInt64) -> String {
      said(.load(what: .album(id: "al1"), index: index, positionMs: ms))
    }
    let point = ResumePoint(
      songId: "s4", index: 3, positionMs: 58_000, songDurationMs: 202_000, updatedAt: nil, updatedBy: nil)
    for button in [AlbumPlay.fromStart, .resume(point), .goOn, .pause] { music.press(button, album: "al1") }
    music.play(song: "s2", of: page(.sample("al1")))
    music.play(song: "gone", of: page(.sample("al1")))
    #expect(asked.all == [load(0, 0), load(3, 58_000), said(.play), said(.pause), load(1, 0)])
  }

  /// REQ-BRW-02, 05: the buttons and rows of Home, an artist and a playlist send the right place and position.
  @Test func theButtonsAndRowsOfTheOtherPages() {
    func said(_ press: Press) -> String { "\(press)" }
    func load(_ what: Load, _ index: UInt32 = 0, _ ms: UInt64 = 0) -> String {
      said(.load(what: what, index: index, positionMs: ms))
    }
    let artist = load(.artist(id: "ar", order: .discography, shuffle: false))
    for button in [AlbumPlay.fromStart, .goOn, .pause] { music.press(button, artist: "ar") }
    let left = Album.sample("al1") {
      $0.resume = ResumePoint(
        songId: "s4", index: 3, positionMs: 58_000, songDurationMs: 202_000, updatedAt: nil, updatedBy: nil)
    }
    music.press(cover: left)
    music.play(album: left.id)
    music.press(cover: .sample("al2"))
    let list = PlaylistPage(
      playlist: Playlist(
        id: "pl", name: "Mix", comment: nil, songCount: 2, durationMs: 0, cover: nil, accent: nil, ownerId: nil,
        ownerName: nil, readOnly: false, version: 1, updatedAt: nil, mosaic: []),
      songs: [.sample("s1"), .sample("s1")])
    // The same song twice: the row's place counts, not the song.
    for place in [1, 2, -1] { music.play(place: place, of: list) }
    #expect(
      asked.all == [
        artist, said(.play), said(.pause), load(.album(id: "al1"), 3, 58_000), load(.album(id: "al1")),
        load(.album(id: "al2")), load(.playlist(id: "pl"), 1),
      ])
  }

  /// REQ-BRW-04: Shuffle on the page of an album or a playlist.
  @Test func songsInAnyOrder() {
    let ids = (1...40).map { "s\($0)" }
    music.shuffle(ids, name: String(repeating: "ä", count: 120))
    music.shuffle([], name: "Nothing")
    let presses = core.presses.withLock { $0 }
    guard presses.count == 1, case .load(.songs(let songs, let name), 0, 0) = presses[0] else {
      Issue.record("\(presses)")
      return
    }
    #expect(songs != ids && songs.sorted() == ids.sorted())
    #expect(name == String(repeating: "ä", count: 100))
  }

  /// A search's song plays its album from there; a song of no album that can be read plays alone.
  @Test func aSearchedSong() async throws {
    core.library.withLock { $0.pages["al1"] = page(.sample("al1")) }
    var song = Song.sample("s2")
    song.albumId = "al1"
    music.play(song: song)
    let album = "\(Press.load(what: .album(id: "al1"), index: 1, positionMs: 0))"
    #expect(try await eventually { asked.all.contains(album) })
    song.albumId = "gone"
    music.play(song: song)
    let alone = "\(Press.load(what: .songs(ids: ["s2"], name: nil), index: 0, positionMs: 0))"
    #expect(try await eventually { asked.all.contains(alone) })
  }

  /// §7.7: a queue that ran to its end plays no album, until it starts again here or a DJ goes on.
  @Test func aFinishedQueueHasNoCurrentSong() async throws {
    var live = Live.sample(state: .stopped)
    live.queue?.finished = true
    try await say(.live(live: live))
    #expect(music.current == nil)
    live.nextStation = "st"
    try await say(.live(live: live))
    #expect(music.current?.songID == "s2")
    live.nextStation = nil
    live.here = Here(
      index: 0, songId: "s1", place: Place(positionMs: 0, at: 0, running: true, durationMs: 0), playing: true, gain: nil
    )
    try await say(.live(live: live))
    #expect(music.current?.songID == "s1")
  }

  /// REQ-COL-01, REQ-BRW-09: only the page in front has the colour and reads, and it reads at once when it comes there.
  @Test func onlyThePageInFrontReads() async throws {
    core.library.withLock { $0.pages["al1"] = page(.sample("al1")) }
    func show(_ isInFront: Bool) -> some View {
      Color.clear.shows(.playing).reads(\.[album: "al1"]) { try await $0.album(id: "al1") }
        .environment(\.isInFront, isInFront).environment(music)
    }
    let host = NSHostingView(rootView: show(false))
    let window = NSWindow(
      contentRect: CGRect(x: 0, y: 0, width: 100, height: 100), styleMask: [], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    try await Task.sleep(for: .milliseconds(100))
    #expect(asked.all.isEmpty)

    host.rootView = show(true)
    #expect(try await eventually { asked.all.count == 2 && music.pages[album: "al1"].value != nil })
    #expect(Set(asked.all) == ["\(Showing.playing)", "album al1"])

    // A change beneath another page is read on the return, without the wait for more.
    host.rootView = show(false)
    host.layoutSubtreeIfNeeded()
    try await Task.sleep(for: .milliseconds(100))
    try await say(.readPageAgain)
    #expect(asked.all.count == 2)
    host.rootView = show(true)
    #expect(try await eventually { asked.all.count == 4 })
    #expect(waited.all.isEmpty)

    // In front it waits until Segno's news settle.
    try await say(.readPageAgain)
    #expect(try await eventually { waited.all == ["\(Duration.milliseconds(1_500))"] })
    #expect(asked.all.count == 4)
    music.refresh()
    #expect(try await eventually { asked.all.count == 5 })
  }

  /// REQ-SES-09
  @Test func versionsThatDoNotFitAreSaid() async throws {
    #expect(Words.of(music.versions) == nil)
    for (versions, error) in [(Versions.appTooOld, SignInError.AppTooOld), (.serverTooOld, .ServerTooOld)] {
      try await say(.versions(versions: versions), .connection(connection: .wrongVersion))
      let words = try #require(Words.of(music.versions))
      #expect(Words.unreachable(music.connection, music.versions) == words && Words.of(signIn: error) == words)
      // It is known, but not why this one failed.
      for connection in [Connection.noAnswer, .serverError] {
        #expect(Words.unreachable(connection, versions) == Words.unreachable(connection, .fit))
      }
    }
    try await say(.connection(connection: .online), .connection(connection: .reconnecting))
    #expect(music.versions == .serverTooOld)
    try await say(.versions(versions: .fit))
    #expect(Words.of(music.versions) == nil)
  }

  /// A press that cannot be done is not lost in silence, and is said once.
  @Test func anAlbumThatCannotBeReadIsSaid() async throws {
    let failed = Update.notice(notice: .notAdded(why: .noAnswer))
    ear?.update(update: failed)
    #expect(try await eventually { music.said != nil })
    let first = try #require(music.said)
    ear?.update(update: failed)
    #expect(try await eventually { music.said != first })
    // The time of the first one is over, not that of the second.
    music.heard(first)
    let second = try #require(music.said)
    #expect(second.words == first.words)
    music.heard(second)
    #expect(music.said == nil)
  }

  /// REQ-QUE-06: this Mac is ahead of Segno's view of the queue.
  @Test func whatIsOn() async throws {
    #expect(music.current == nil && !music.plays && music.output == nil)
    try await say(.live(live: .sample(state: .playing, holder: "pixel")))
    #expect(music.current?.songID == "s2" && music.current?.albumID == "al2")
    #expect(music.plays && music.output?.name == "Pixel 9")
    #expect(music.playingGlyph.name == "smartphone" && music.playingGlyph.words == "Playing on Pixel 9")

    let here = Here(
      index: 0, songId: "s1", place: Place(positionMs: 0, at: 0, running: false, durationMs: 0), playing: false,
      gain: nil)
    try await say(.live(live: .sample(state: .playing, here: here, holder: "mac", station: "st")))
    #expect(music.current?.songID == "s1" && music.current?.albumID == "al1")
    #expect(!music.plays && music.output == nil)
    #expect(music.playingGlyph.name == "speaker.fill" && music.playingGlyph.isHere)
  }
}

/// REQ-COL-04, 05, 08
@MainActor
struct ThemeTests {
  private struct Slow: Error {}

  /// The colour comes at once and the cover later. A cover of a colour that is gone never comes.
  @Test func aLateCoverIsDropped() async throws {
    let folder = TestFolder()
    _ = try folder.settings()
    let file = folder.url.appending(path: "cover.jpg")
    try writePicture(192, to: file)
    let covers = Covers { cover, pixels, _ in
      #expect(pixels == 192)
      if cover.id == "slow" { try? await Task.sleep(for: .milliseconds(150)) }
      return file.path
    }
    let theme = Theme(covers: covers)
    theme.take(Colour(palette: .blue, cover: Cover(id: "slow", generated: false)))
    #expect(theme.palette == .blue && theme.cover == nil)
    var other = Palette.blue
    other.raw = 0xFF0000
    theme.take(Colour(palette: other, cover: Cover(id: "quick", generated: false)))
    #expect(try await eventually { theme.cover != nil })
    let quick = theme.cover
    try await Task.sleep(for: .milliseconds(300))
    #expect(theme.palette == other && theme.cover === quick)
    // Known already, it comes with its colour.
    theme.take(Colour(palette: .blue, cover: nil))
    #expect(theme.cover == nil)
    theme.take(Colour(palette: other, cover: Cover(id: "quick", generated: false)))
    #expect(theme.cover === quick)
  }

  @Test func highContrastLeavesTheAlbumsColour() {
    let theme = Theme(covers: Covers { _, _, _ in throw Slow() })
    theme.take(Colour(palette: .blue, cover: nil))
    #expect(theme.fill != .primary && theme.text != .primary && theme.fill != theme.text)
    theme.isHighContrast = true
    #expect(theme.fill == .primary && theme.text == .primary)
  }
}

/// The real one may give up a picture at any moment.
private final class Keeper: NSCache<NSString, CGImage>, @unchecked Sendable {
  private let kept = NSMutableDictionary()
  override func object(forKey key: NSString) -> CGImage? { kept.object(forKey: key) as! CGImage? }
  override func setObject(_ image: CGImage, forKey key: NSString, cost: Int) { kept.setObject(image, forKey: key) }
}

/// REQ-BRW-11
@MainActor
final class CoversTests {
  private let folder = TestFolder()
  private let asked = Notes()
  private let cover = Cover(id: "cv", generated: false)

  init() throws {
    _ = try folder.settings()
    try writePicture(192, to: folder.url.appending(path: "good.jpg"))
    // As a download that broke off: the header is there, the end is not.
    let whole = try Data(contentsOf: folder.url.appending(path: "good.jpg"))
    try whole.prefix(whole.count / 2).write(to: folder.url.appending(path: "half.jpg"))
  }

  /// `first` is the file until the core is asked for a new copy.
  private func covers(first: String, then second: String = "good.jpg") -> Covers {
    Covers(images: Keeper()) { [asked, url = folder.url] _, pixels, again in
      asked.note("\(pixels)\(again ? " again" : "")")
      try? await Task.sleep(for: .milliseconds(20))
      return url.appending(path: again ? second : first).path
    }
  }

  @Test func oneFileForAllWhoAsk() async throws {
    let covers = covers(first: "good.jpg")
    #expect(covers.ready(cover, .standard) == nil)
    async let one = covers.image(cover, .standard)
    async let two = covers.image(cover, .standard)
    let (first, second) = try await (one, two)
    #expect(first === second && asked.all == ["472"])
    // In its first frame a larger place has the smaller picture.
    #expect(covers.ready(cover, .standard) === first && covers.ready(cover, .large) === first)
    let large = try await covers.image(cover, .large)
    #expect(covers.ready(cover, .large) === large && asked.all == ["472", "960"])
  }

  @Test(arguments: ["half.jpg", "missing.jpg"]) func aDamagedFileIsFetchedAgain(file: String) async throws {
    let image = try await covers(first: file).image(cover, .small)
    #expect(image.width == 192 && asked.all == ["192", "192 again"])
  }

  @Test func aCoverDamagedAtSegnoIsNotAskedForForever() async throws {
    let covers = covers(first: "half.jpg", then: "half.jpg")
    await #expect(throws: Covers.Damaged.self) { try await covers.image(cover, .small) }
    #expect(asked.all.count == 2 && covers.ready(cover, .small) == nil)
  }
}
