import Foundation
import SegnoClient
import Testing

@testable import SegnoApp

/// What the queue's presses ask of the core (REQ-QUE-03 to 05, 08, REQ-BRW-08).
@Suite("Queue presses")
@MainActor
struct QueuePressTests {
  private let asked = Notes()
  private let core: FakeCore
  private let music: Music
  private let hear: (Update) -> Void

  init() throws {
    let core = FakeCore(asked.note)
    var heard: (any Listener)?
    music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      start: { listener in
        heard = listener
        return core
      }, signedOut: { _ in })
    self.core = core
    let listener = try #require(heard)
    hear = { listener.update(update: $0) }
  }

  private func said(_ press: Press) -> String { "\(press)" }

  /// The core has said what became of every press until now.
  private func endAll() {
    for id in 0..<core.presses.withLock(\.count) { music.queue.ended(PressID(id + 1)) }
  }

  /// The live queue is s1, s2, s3 at s2.
  private func say(_ live: Live) async throws {
    let before = music.changes
    hear(.live(live: live))
    hear(.songs(songs: ["s1", "s2", "s3"].map { Song.sample($0) }, missing: []))
    hear(.readPageAgain)
    try #require(try await eventually { music.changes > before })
  }

  @Test("a song is removed only after what was added before it has arrived, whichever way that was")
  func editsWaitForEveryAdd() async throws {
    try await say(.sample(state: .paused))
    let ways: [(Music) -> Void] = [
      { $0.playNext(["n"]) }, { $0.addToQueue(["n"]) }, { $0.playNext(artist: "ar") }, { $0.addToQueue(artist: "ar") },
      { _ = $0.drop([.songs(["n"])], before: nil) }, { _ = $0.drop([.artist("ar")], before: nil) },
    ]
    for (index, way) in ways.enumerated() {
      let before = asked.all.count
      way(music)
      music.queue.remove([music.queue.rows.ids[0]])
      #expect(asked.all.count == before + 1 && music.queue.rows.ids.count == 2, "\(index)")
      // Refused. The song goes, and that is refused as well.
      endAll()
      #expect(asked.all.last == said(.remove(indices: [0], songIds: ["s1"])), "\(index)")
      endAll()
      #expect(music.queue.rows.ids.count == 3, "\(index)")
    }
  }

  @Test("what is dragged from the library is inserted where it was dropped")
  func drops() async throws {
    try await say(.sample(state: .paused))
    let ids = music.queue.rows.ids
    let at = { (songs: Songs) in self.said(.insert(songs: songs, at: 1, before: "s1", after: "s2")) }
    let drops: [(MusicDrag, Songs)] = [
      (.album("al"), .album(id: "al")), (.songs(["x", "x"]), .ids(ids: ["x", "x"])),
      (.disc(album: "al", number: 2), .disc(albumId: "al", number: 2)), (.playlist("p"), .playlist(id: "p")),
      (.artist("ar"), .artist(id: "ar", order: .discography, shuffle: false)),
    ]
    // None waits for the one before: the core keeps the order.
    for (drag, _) in drops { #expect(music.drop([drag], before: ids[1])) }
    #expect(asked.all == drops.map { at($0.1) })
    #expect(music.drop([.songs([])], before: nil) && asked.all.count == drops.count)
    // One comes before an edit that waits, and the next ones stay behind it.
    endAll()
    music.queue.remove([ids[0]])
    #expect(music.drop([.album("al")], before: nil))
    music.addToQueue(["y"])
    music.playNext(album: "al")
    #expect(asked.all.count == drops.count + 1)
    endAll()
    #expect(
      asked.all.suffix(3) == [
        said(.insert(songs: .album(id: "al"), at: 3, before: "s3", after: nil)), said(.append(songs: .ids(ids: ["y"]))),
        said(.playNext(songs: .album(id: "al"))),
      ])
  }

  @Test("an album that cannot be read is said, and only what waited for it goes on")
  func notAdded() async throws {
    try await say(.sample(state: .paused))
    let ids = music.queue.rows.ids
    music.addToQueue(album: "gone")
    music.addToQueue(["n"])
    // To the end, so after both.
    music.move(queued: [ids[0]], before: nil)
    #expect(asked.all.count == 2)
    let words: [(AddFailure, String)] = [
      (.gone, Words.of(read: ReadError.Gone)), (.noAnswer, Words.of(read: ReadError.NoAnswer)),
      (.empty, "There are no songs in it."),
    ]
    hear(.pressed(id: 1, outcome: .failed))
    for (why, words) in words {
      hear(.notice(notice: .notAdded(why: why)))
      #expect(try await eventually { music.said?.words == words })
      // The song is still on its way.
      #expect(asked.all.count == 2)
    }
    music.queue.follow(.sample(["s1", "s2", "s3", "n"]), at: nil)
    music.queue.ended(2)
    #expect(asked.all.last == said(.move(indices: [0], songIds: ["s1"], to: 3)))
  }

  @Test("the core gives up the album it reads when the Mac sleeps or the app ends: an edit that waited goes out before")
  func editBeforeTheEnd() async throws {
    try await say(.sample(state: .paused))
    let move = said(.move(indices: [0], songIds: ["s1"], to: 2))
    for (last, end) in [("sleep 2000", { $0.sleep() }), (move, { _ = $0.end() })] as [(String, (Music) -> Void)] {
      music.addToQueue(album: "al")
      music.move(queued: [music.queue.rows.ids[0]], before: nil)
      #expect(asked.all.last == said(.append(songs: .album(id: "al"))))
      end(music)
      #expect(asked.all.contains(move) && asked.all.last == last)
      endAll()
    }
  }

  @Test("a drop on Now Playing, and Play Next, go right after the current song")
  func playNext() async throws {
    try await say(.sample(state: .playing, holder: "mac"))
    let ids = music.queue.rows.ids
    music.playNext(queued: [ids[0], ids[1]])
    #expect(asked.all == [said(.move(indices: [0], songIds: ["s1"], to: 1))])
    #expect(music.queue.rows.ids == [ids[1], ids[0], ids[2]])
    var live = Live.sample(state: .playing, holder: "mac")
    live.queue?.items = ["s2", "s1", "s3"]
    live.queue?.currentIndex = 0
    try await say(live)
    endAll()
    #expect(music.dropToPlayNext([.queue([ids[2]])]))
    #expect(asked.all.last == said(.move(indices: [2], songIds: ["s3"], to: 1)))
    live.queue?.items = ["s2", "s3", "s1"]
    try await say(live)
    endAll()
    #expect(music.dropToPlayNext([.songs(["x"])]))
    #expect(
      try await eventually {
        asked.all.last == said(.insert(songs: .ids(ids: ["x"]), at: 1, before: "s2", after: "s3"))
      })
  }

  @Test("a DJ's queue takes drops and removals; what Segno refuses goes back")
  func ofADJ() async throws {
    try await say(.sample(state: .playing, holder: "mac", station: "calm"))
    let ids = music.queue.rows.ids
    #expect(music.drop([.queue([ids[2]])], before: ids[0]))
    #expect(asked.all.last == said(.move(indices: [2], songIds: ["s3"], to: 0)))
    #expect(music.queue.rows.ids == [ids[2], ids[0], ids[1]])
    // What is said about something else takes nothing back.
    hear(.notice(notice: .refused(why: .queueChanged)))
    #expect(try await eventually { music.said?.words == "The queue changed meanwhile" })
    #expect(music.queue.rows.ids != ids)
    hear(.pressed(id: 1, outcome: .failed))
    #expect(try await eventually { music.queue.rows.ids == ids })
    #expect(music.drop([.songs(["x"])], before: nil))
    #expect(
      try await eventually {
        asked.all.last == said(.insert(songs: .ids(ids: ["x"]), at: 3, before: "s3", after: nil))
      })
  }

  @Test("queues: the live one plays on, another goes on where it was, a new one is empty or starts here")
  func queues() async throws {
    #expect(!music.canStartQueue)
    try await say(.sample(state: .paused))
    #expect(music.canStartQueue)
    func queue(_ id: String) -> EarlierQueue {
      EarlierQueue(
        id: id, title: "", songCount: 1, playedAt: nil, playedBy: nil, finished: false, albums: [], cutBefore: false,
        cutAfter: false,
        leftOutBefore: 0, leftOutAfter: 0)
    }
    hear(.queues(queues: [queue("q"), queue("r")]))
    #expect(try await eventually { music.queues?.count == 2 })
    music.choose(queue("r"))
    music.choose(queue("q"))
    music.startQueue(from: music.queue.rows.ids[1])
    music.startQueue()
    #expect(
      asked.all == [
        said(.switch(queueId: "r")), said(.play),
        said(.load(what: .songs(ids: ["s2", "s3"], name: nil), index: 0, positionMs: 0)), said(.new),
      ])
    #expect(!music.isPlaying(queue("q")))
    try await say(.sample(state: .playing, holder: "mac"))
    #expect(music.isPlaying(queue("q")) && !music.isPlaying(queue("r")))
    music.choose(queue("q"))
    #expect(asked.all.count == 4)
    var empty = Live.sample(state: .paused)
    empty.queue = .sample([])
    try await say(empty)
    #expect(!music.canStartQueue)
  }

  @Test("the playlist's name comes from the albums; a failure stays until it was seen")
  func save() async throws {
    #expect(SaveQueue(music) == nil)
    try await say(.sample(state: .paused))
    func name(_ albums: [String]) -> String {
      SaveQueue.name(
        for: albums.enumerated().map { index, album in
          var song = QueueSong.sample(index, album)
          song.song?.albumName = album
          return song
        }, today: Date(timeIntervalSince1970: 1_796_000_000), calendar: Calendar(identifier: .iso8601))
    }
    #expect(name(["Omega", "Omega"]) == "Omega" && name(["Omega", "Epica", "Omega"]) == "Omega, Epica")
    #expect(name(["Omega", "Epica", "Nova"]) == "Omega + 2 more" && name([""]) == "Queue 2026-11-30")

    let sheet = try #require(SaveQueue(music))
    #expect(sheet.summary == "2 albums, 3 songs, 10m" && sheet.spokenSummary == "2 albums, 3 songs, 10 minutes")
    sheet.name = "  "
    #expect(!sheet.canSave)
    sheet.name = " Mix "
    core.library.withLock { $0.error = .NoAnswer }
    await sheet.save()
    #expect(sheet.failure == Words.of(read: ReadError.NoAnswer) && !sheet.isDone && sheet.canSave)
    sheet.failure = nil
    core.library.withLock { ($0.error, $0.takes) = (nil, .milliseconds(50)) }
    async let first: Void = sheet.save()
    #expect(try await eventually { asked.all.count == 2 } && !sheet.canSave)
    // Return again, before Segno has answered.
    await sheet.save()
    await first
    #expect(sheet.isDone && asked.all == ["save Mix of q", "save Mix of q"])
    // It is still the queue that the sheet shows.
    var other = Live.sample(state: .paused)
    other.queue?.id = "r"
    try await say(other)
    await sheet.save()
    #expect(sheet.failure == nil && asked.all.last == "save Mix of q" && asked.all.count == 3)
  }

  @Test("the words of an earlier queue")
  func facts() throws {
    let now = Date(timeIntervalSince1970: 1_796_040_000)
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
    func time(_ ago: Double) -> String? {
      QueueFacts.time(UInt64((now.timeIntervalSince1970 - ago) * 1_000), now: now, calendar: calendar)
    }
    #expect(time(-90) == "just now" && time(20) == "just now" && time(300) == "5 minutes ago")
    #expect(time(3_700) == "1 hour ago" && time(86_400) == "yesterday" && time(3 * 86_400) == "3 days ago")
    let album = { (title: String, played: Bool, resume: Double?) in
      QueuedAlbum(title: title, artistName: "Epica", cover: nil, songCount: 4, played: played, resume: resume)
    }
    var queue = EarlierQueue(
      id: "q", title: "Omega", songCount: 20, playedAt: nil, playedBy: nil, finished: false,
      albums: [album("A", true, nil), album("B", false, 0.5), album("C", false, nil), album("D", false, nil)],
      cutBefore: true, cutAfter: true, leftOutBefore: 10, leftOutAfter: 1)
    #expect(QueueFacts.cut(queue) == "10 earlier albums · 1 more after")
    #expect(QueueFacts.cover(0, of: queue) == "A · Epica\n11th of 15 · played")
    #expect(QueueFacts.cover(1, of: queue) == "B · Epica\n12th of 15 · resumes here")
    #expect(QueueFacts.cover(2, of: queue) == "C · Epica\n13th of 15 · up next")
    #expect(QueueFacts.cover(3, of: queue) == "D · Epica\n14th of 15")
    (queue.leftOutBefore, queue.leftOutAfter) = (20, 0)
    #expect(QueueFacts.cut(queue) == "20 earlier albums" && QueueFacts.cover(0, of: queue).contains("21st of 24"))
    #expect(QueueFacts.spoken(queue, isPlaying: true, device: "This Mac", time: "now") == "Playing, This Mac, now")
  }
}
