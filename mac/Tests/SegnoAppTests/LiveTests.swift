import Foundation
import SegnoClient
import Testing

@testable import SegnoApp

/// The real core against a real Segno. Silent. Only through scripts/check-live. One after the other, as each signs in as the
/// same computer.
@MainActor @Suite(.serialized, .enabled(if: Names.this.testSetting("SEGNO_APP_PASSWORD_FILE") != nil))
struct LiveTests {
  /// Always the same one, so that Segno does not list a new computer with every run.
  private static let installID = "00000000-0000-4000-8000-000000000001"

  private func until(_ what: Comment, _ holds: () -> Bool) async throws {
    for _ in 0..<750 where !holds() { try await Task.sleep(for: .milliseconds(20)) }
    try #require(holds(), what)
  }

  private let folder = TestFolder()

  private func start() async throws -> AppModel {
    try #require(Names.this.isSilent)
    let settings = try folder.settings()
    settings.set(Self.installID, forKey: "install-id")
    let nowhere = Tokens(read: { _ in nil }, write: { _, _ in }, keepOnly: { _ in })
    let model = AppModel(names: .this, settings: settings, tokens: nowhere)
    await model.begin()
    return model
  }

  @Test func signingInAndOut() async throws {
    let model = try await start()
    let device = ThisMac.device(.this, settings: model.settings)
    let (user, address, password) = try #require(try Names.this.testSignIn())

    await model.signIn(server: address, user: user, password: "not \(password)")
    #expect(model.message == Words.of(signIn: SignInError.Credentials))

    await model.signIn(server: address, user: user, password: password)
    try await until("online") { model.music?.connection == .online }
    // Segno confirms that it revoked the token, else there is a message (REQ-SES-03).
    await model.signOut()
    #expect(model.music == nil && model.message == nil)

    await model.signIn(server: address, user: user, password: password)
    try await until("online again") { model.music?.connection == .online }
    // A sign-in with the same id takes the token of the one before away (§3.1; REQ-SES-04).
    let other = try await signIn(address: address, user: user, password: password, device: device)
    try await until("signed out by Segno") { model.message == Words.signedOutBySegno }
    #expect(await signOut(address: address, token: other.token, device: device))
  }

  /// REQ-BRW-03, 04, 11, REQ-COL-05: an album from the list to its page, its cover and its colour, and what is pressed
  /// there. The stars are as before afterwards.
  @Test func anAlbum() async throws {
    let model = try await start()
    let (user, address, password) = try #require(try Names.this.testSignIn())
    await model.signIn(server: address, user: user, password: password)
    let music = try #require(model.music)
    try await until("online") { music.isConnected && music.live != nil }

    for order in AlbumOrder.all { await music.read(\.[albums: order]) { try await AlbumGroup.read($0, order) } }
    #expect(AlbumOrder.all.allSatisfy { music.pages[albums: $0].failure == nil })
    let groups = try #require(music.pages[albums: .title].value)
    #expect(groups.allSatisfy(\.isLetter) && Set(groups.map(\.id)).count == groups.count)
    let listed = try #require(
      groups.flatMap(\.albums).first {
        $0.songCount > 2 && $0.cover != nil && $0.accent != nil && $0.id != music.current?.albumID
      })

    await music.read(\.[album: listed.id]) { try await $0.album(id: listed.id) }
    let page = try #require(music.pages[album: listed.id].value)
    #expect(page.songs.count == Int(listed.songCount))
    let cover = try #require(page.album.cover)
    #expect(try await music.covers.image(cover, .small).width == 192)
    music.showing(.own(cover: cover, palette: page.album.accent))
    try await until("the album's colour") { music.theme.palette == page.album.accent && music.theme.cover != nil }

    let before = music.rating(of: page.album)
    for rating in [before == 2 ? 3 : 2, before] {
      music.rate(page.album, rating)
      try await until("\(rating) stars") { music.rating(of: page.album) == rating }
    }
    #expect(music.said == nil)

    music.play(album: listed.id, from: 1)
    try await until("the second song plays here") {
      music.plays && music.output == nil && music.current?.songID == page.songs[1].id
    }
    #expect(music.current?.albumID == listed.id)
    music.addToQueue(album: listed.id)
    try await until("twice as many songs") { music.live?.queue?.items.count == 2 * page.songs.count }
    music.pause()
    try await until("paused") { !music.plays }
    await model.signOut()
    #expect(model.message == nil)
  }

  private struct Second {
    let music: Music
    let token: String
    let device: ThisDevice
    /// Its cache and what it keeps for later.
    let folder: TestFolder
  }

  /// Another device of the same user, in this process.
  private func another(_ address: String, _ user: String, _ password: String) async throws -> Second {
    let folder = TestFolder()
    let settings = try folder.settings()
    settings.set("00000000-0000-4000-8000-000000000002", forKey: "install-id")
    var device = ThisMac.device(.this, settings: settings)
    device.name = "Second"
    let session = try await signIn(address: address, user: user, password: password, device: device)
    let account = SignedIn(
      address: session.address, serverID: session.serverId, serverName: session.serverName, userID: session.userId,
      userName: session.userName, deviceID: session.deviceId)
    let place = Account(
      address: account.address, serverId: account.serverID, userId: account.userID, folder: folder.url.path,
      cache: folder.url.path)
    let music = try Music(
      account: account,
      start: { [device] in
        try SegnoCore.start(account: place, token: session.token, device: device, silent: true, listener: $0)
      }, signedOut: { _ in })
    try await until("the second device online") { music.isConnected && music.live != nil }
    return Second(music: music, token: session.token, device: device, folder: folder)
  }

  /// The time never leaves `range` while `rounds` looks, 20 ms apart, are taken at it.
  private func stays(_ position: Position, in range: ClosedRange<UInt64>, rounds: Int = 75) async throws {
    for _ in 0..<rounds {
      try #require(range.contains(position.ms), "the song is at \(position.ms)")
      try await Task.sleep(for: .milliseconds(20))
    }
  }

  /// REQ-PLY-01, REQ-PLY-13, REQ-CON-02, 03, 08, 09, REQ-QUE-07: the place while it plays, sought and paused, here and on
  /// another device, and a DJ. The dislike is taken back.
  @Test func thePlayer() async throws {
    let model = try await start()
    let (user, address, password) = try #require(try Names.this.testSignIn())
    await model.signIn(server: address, user: user, password: password)
    let music = try #require(model.music)
    try await until("online") { music.isConnected && music.live != nil }
    await music.read(\.[albums: .title]) { try await AlbumGroup.read($0, .title) }
    let albums = try #require(music.pages[albums: .title].value).flatMap(\.albums).filter { $0.songCount > 2 }
    let album = try #require(albums.max { $0.durationMs / UInt64($0.songCount) < $1.durationMs / UInt64($1.songCount) })
    let position = music.position

    music.play(album: album.id, from: 1)
    try await until("it plays here") {
      music.live?.here != nil && music.now?.entry.index == 1 && position.place.running
    }
    let length = position.place.durationMs
    try #require(length > 15_000)
    let quarter = length / 4

    music.seek(to: quarter)
    try await stays(position, in: quarter...(quarter + 2_500))
    music.pause()
    try await until("paused") { !music.plays && !position.place.running }
    let rest = position.ms
    try await stays(position, in: (rest - 400)...(rest + 400))
    #expect(music.output == nil)

    let second = try await another(address, user, password)
    let other = second.music
    try await until("the second device is there") { music.players.contains { $0.id == other.account.deviceID } }
    music.move(to: try #require(music.players.first { $0.id == other.account.deviceID }))
    try await until("it plays there") { other.live?.here != nil && other.position.place.running }
    try await until("and is shown here") { music.elsewhere?.words == "Playing on Second" && position.place.running }
    // The live view can come before the answer to the press, which ends the move.
    try await until("the move is over") { music.live?.movingToId == nil && music.now == other.now }
    #expect(max(position.ms, other.position.ms) - min(position.ms, other.position.ms) < 700)

    music.seek(to: 2 * quarter)
    try await stays(position, in: (2 * quarter - 100)...(2 * quarter + 2_500))
    #expect(max(position.ms, other.position.ms) - min(position.ms, other.position.ms) < 700)
    music.pause()
    try await until("paused there") { music.elsewhere?.state == .paused && !other.plays }
    music.playOrPause()
    try await until("it goes on there") { music.elsewhere?.state == .playing && other.live?.here != nil }
    music.previous()
    try await until("from its start") { position.ms < quarter && other.position.ms < quarter }
    music.move(to: try #require(music.players.first { music.isOwn($0) }))
    try await until("back here") { music.live?.here != nil && music.output == nil && other.live?.here == nil }

    await music.readStations()
    let station = try #require(music.player.stations.value?.first { $0.id == "liked" })
    music.choose(station)
    // The core's `here` is the old queue's song for a moment.
    try await until("the DJ plays") {
      music.live?.queue?.station == station.id && music.live?.here?.songId == music.live?.queue?.now?.songId
        && position.place.running
    }
    let disliked = try #require(music.now?.albumID)
    music.dislikeAlbum()
    try await until("Segno has the dislike") { music.player.disliked != nil }
    try await until("another album") { music.now.map { $0.albumID != disliked } == true }
    music.undo(try #require(music.player.disliked))
    music.pause()
    try await until("paused") { !music.plays }
    #expect(music.said == nil && other.said == nil)

    second.music.end()()
    #expect(await signOut(address: address, token: second.token, device: second.device))
    await model.signOut()
    #expect(model.message == nil)
  }

  /// The place is not in `live`.
  private func sounds(_ music: Music) -> Bool { music.live?.here?.playing == true && music.position.place.running }

  /// Moves the music and waits until only `new` sounds. `by` presses. The place goes on, and both sound for `both` at the most.
  private func move(from old: Music, to new: Music, by presser: Music, both: Duration) async throws {
    let clock = ContinuousClock()
    let (place, start) = (new.position.ms, clock.now)
    var together = Duration.zero
    presser.move(to: try #require(presser.players.first { $0.id == new.account.deviceID }))
    var last = clock.now
    while !(sounds(new) && !sounds(old)) {
      try #require(start.duration(to: clock.now) < .seconds(8), "it does not move")
      try await Task.sleep(for: .milliseconds(5))
      if sounds(old) && sounds(new) { together += last.duration(to: clock.now) }
      last = clock.now
    }
    #expect(together <= both)
    let gone = UInt64(start.duration(to: clock.now) / .milliseconds(1))
    #expect(abs(Int(new.position.ms) - Int(place + gone)) < 600, "the place goes on")
    try await until("the move is over") { presser.live?.movingToId == nil }
  }

  /// REQ-CON-08, REQ-PLY-09, REQ-CON-02: two computers with the real core. Who presses does not matter.
  @Test func twoDevices() async throws {
    let model = try await start()
    let (user, address, password) = try #require(try Names.this.testSignIn())
    await model.signIn(server: address, user: user, password: password)
    let music = try #require(model.music)
    try await until("online") { music.isConnected && music.live != nil }
    let second = try await another(address, user, password)
    let other = second.music
    try await until("both are there") { music.players.count > 1 && other.players.count > 1 }
    await music.read(\.[albums: .title]) { try await AlbumGroup.read($0, .title) }
    let albums = try #require(music.pages[albums: .title].value).flatMap(\.albums).filter { $0.songCount > 2 }
    let album = try #require(albums.max { $0.durationMs / UInt64($0.songCount) < $1.durationMs / UInt64($1.songCount) })

    // Segno may give the first start to the computer that played last.
    music.play(album: album.id, from: 0)
    try await until("one plays") { sounds(music) || sounds(other) }
    if !sounds(music) { try await move(from: other, to: music, by: music, both: .zero) }
    let length = music.position.place.durationMs
    try #require(length > 15_000)
    music.seek(to: length / 4)
    try await until("both know the place") { other.position.ms >= length / 4 }

    // Who takes the music lets the other one stop first. Who gives it away plays until the other one has begun.
    try await move(from: music, to: other, by: other, both: .zero)
    try await move(from: other, to: music, by: other, both: .milliseconds(150))
    try await move(from: music, to: other, by: music, both: .milliseconds(150))

    music.seek(to: length / 2)
    music.seek(to: length / 4)
    try await until("the last press counts") { abs(Int(other.position.ms) - Int(length / 4)) < 1_000 }
    try await until("on both") { abs(Int(music.position.ms) - Int(other.position.ms)) < 300 }

    // A Pause takes the move back, and it stays silent.
    music.move(to: try #require(music.players.first { music.isOwn($0) }))
    music.pause()
    try await until("paused") { !music.plays && !other.plays && music.live?.movingToId == nil }
    for _ in 0..<50 {
      try #require(!sounds(music) && !sounds(other))
      try await Task.sleep(for: .milliseconds(20))
    }
    #expect(music.said == nil && other.said == nil)

    music.playOrPause()
    other.playOrPause()
    try await until("one plays again") { sounds(music) || sounds(other) }
    for _ in 0..<50 {
      try #require(sounds(music) != sounds(other), "exactly one sounds")
      try await Task.sleep(for: .milliseconds(20))
    }
    music.pause()
    try await until("paused at the end") { !music.plays && !other.plays }

    second.music.end()()
    #expect(await signOut(address: address, token: second.token, device: second.device))
    await model.signOut()
    #expect(model.message == nil)
  }

  /// REQ-QUE-01 to 05, REQ-BRW-08, REQ-CON-06: a queue that two devices edit, also at once.
  @Test func theQueue() async throws {
    let model = try await start()
    let (user, address, password) = try #require(try Names.this.testSignIn())
    await model.signIn(server: address, user: user, password: password)
    let music = try #require(model.music)
    try await until("online") { music.isConnected && music.live != nil }
    await music.read(\.[albums: .title]) { try await AlbumGroup.read($0, .title) }
    let albums = try #require(music.pages[albums: .title].value).flatMap(\.albums).filter { $0.songCount > 2 }
    try #require(albums.count > 1)
    let (queue, second) = (music.queue, try await another(address, user, password))
    let other = second.music.queue
    func shown(_ queue: LiveQueue) -> [String] { queue.rows.songs.map(\.songID) }

    // The queue before may have as many songs.
    let old = music.live?.queue?.id
    music.play(album: albums[0].id, from: 0)
    try await until("both have it") {
      music.live?.queue?.id != old && second.music.live?.queue?.id == music.live?.queue?.id
        && shown(queue) == music.live?.queue?.items && shown(queue).count == Int(albums[0].songCount)
        && shown(other) == shown(queue) && queue.current != nil
    }
    let first = queue.rows.songs
    let whole = shown(queue)
    music.pause()

    // Shown before Segno answers.
    music.remove(queued: [first[2].id])
    #expect(!queue.rows.ids.contains(first[2].id))
    try await until("gone there too") { shown(other).count == whole.count - 1 && shown(other) == shown(queue) }

    // The same album again: every song is in it twice.
    music.drop([.album(albums[0].id)], before: nil)
    try await until("twice") { shown(other).count == 2 * whole.count - 1 && shown(other) == shown(queue) }
    let twin = try #require(queue.rows.songs.last { $0.songID == first[1].songID })
    #expect(twin.id != first[1].id)
    music.remove(queued: [twin.id])
    try await until("only the second one") { shown(other).count == 2 * whole.count - 2 && shown(other) == shown(queue) }
    #expect(queue.rows.ids.contains(first[1].id) && !queue.rows.ids.contains(twin.id))

    // Both at once: whichever Segno takes first, the core makes the other one again for the new list (REQ-CON-10).
    let (here, there) = (queue.rows.songs, second.music.queue.rows.ids)
    // The last one is past the end of the list when Segno takes the other edit first.
    let removed = here.count - 2
    let moved = here[removed + 1]
    music.move(queued: [moved.id], before: queue.next())
    second.music.remove(queued: [there[removed]])
    #expect(queue.rows.ids != here.map(\.id) && other.rows.ids.count == there.count - 1)
    var both = here.map(\.songID)
    both.removeLast(2)
    both.insert(moved.songID, at: 1)
    try await until("both edits, on both") {
      shown(queue) == both && shown(other) == both && music.live?.queue?.items == both
        && second.music.live?.queue?.items == both
    }
    #expect(music.said == nil && second.music.said == nil && queue.current == first[0].id)

    // Another queue, and back to the one before.
    let before = (id: music.live?.queue?.id, songs: shown(queue))
    music.startQueue()
    try await until("a new one") { music.live?.queue?.id != before.id && queue.isEmpty && other.isEmpty }
    try await until("the old one is there") { music.queues?.contains { $0.id == before.id } == true }
    music.choose(try #require(music.queues?.first { $0.id == before.id }))
    try await until("back") { music.live?.queue?.id == before.id && shown(queue) == before.songs }
    music.pause()
    try await until("paused") { !music.plays }

    second.music.end()()
    #expect(await signOut(address: address, token: second.token, device: second.device))
    await model.signOut()
    #expect(model.message == nil)
  }
}
