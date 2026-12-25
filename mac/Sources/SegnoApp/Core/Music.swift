import Observation
import SegnoClient

/// What the core said last, for one sign-in (architecture §14). It has no rules of its own: they are the core's.
@MainActor @Observable
final class Music {
  /// How long the core may take for its last words: its pause, the lease and the plays (REQ-DSK-06, REQ-DSK-10).
  private nonisolated static let lastWordsMs: UInt32 = 2_000

  /// How long a message above the capsule stays.
  nonisolated static let readingTime: Duration = .seconds(4)

  let account: SignedIn
  let covers: Covers
  let theme: Theme
  let pages = PageMemory()
  let player = Player()
  let queue: LiveQueue
  /// Where the song is. All else here leaves it out, so that a page is not drawn again for it.
  let position: Position
  private(set) var connection = Connection.connecting
  /// Whether this app and Segno fit together. It stays through an outage.
  private(set) var versions = Versions.fit
  /// The library is there. It stays through an outage.
  var isConnected: Bool { connection == .online || connection == .reconnecting }
  /// Segno's name and version, for About. Nil until they are read.
  private(set) var software: Software?
  /// The live queue, whichever device plays it. The place in the song is not in it, but in `position`.
  var live: Live? {
    didSet { on.follow(live, ownDevice: account.deviceID) }
  }
  private let on = OnNow()
  /// Those with songs, without the DJs', the last one played first (REQ-QUE-05). Nil until they are read.
  private(set) var queues: [EarlierQueue]?
  /// Grows whenever something a page shows may have changed.
  private(set) var changes = 0
  /// The value of `changes` that the user asked for, who does not want to wait.
  private(set) var refreshed = 0
  /// The core's last notice, or a read that a press needed and did not get, until it is `heard`.
  private(set) var said: Said?

  struct Said: Equatable {
    let words: String
    let number: Int
  }

  /// The stars as Segno or a press here said them last. They are newer than what a page has read.
  private var ratings: [String: UInt8] = [:]
  @ObservationIgnored let core: any SegnoCoreProtocol
  @ObservationIgnored let wait: Wait
  /// Segno does not know the token any more.
  @ObservationIgnored private let signedOut: @MainActor (Music) -> Void
  @ObservationIgnored private var hasEnded = false
  @ObservationIgnored private var saidBefore = 0
  @ObservationIgnored private var reading: Task<Void, Never>?
  @ObservationIgnored private var page = Showing.loading
  @ObservationIgnored private var showsPlaying = false
  /// A searched song that waits for its album.
  @ObservationIgnored private var songPlay: Task<Void, Never>?
  /// The headphones went away while it waited. It may still start on another device, which only the core can tell.
  @ObservationIgnored var songIsNotForHere = false

  init(
    account: SignedIn, wait: @escaping Wait = realWait, start: (any Listener) throws -> any SegnoCoreProtocol,
    signedOut: @escaping @MainActor (Music) -> Void
  ) throws {
    self.account = account
    self.wait = wait
    self.signedOut = signedOut
    // The core speaks on a thread of its own. One stream keeps the order.
    let (updates, tell) = AsyncStream.makeStream(of: Update.self)
    let core = try start(Ear(tell))
    self.core = core
    covers = Covers { try await core.cover(cover: $0, pixels: $1, again: $2) }
    theme = Theme(covers: covers)
    queue = LiveQueue(wait: wait) { core.press($0) }
    position = Position { core.steadyNow() }
    queue.lost = { [weak self] in self?.say(Words.of(.queueChanged)) }
    Task { [weak self] in
      for await update in updates { self?.take(update) }
    }
  }

  private final class Ear: Listener {
    private let tell: AsyncStream<Update>.Continuation

    init(_ tell: AsyncStream<Update>.Continuation) {
      self.tell = tell
    }

    deinit {
      tell.finish()
    }

    func update(update: Update) {
      tell.yield(update)
    }
  }

  private func take(_ update: Update) {
    guard !hasEnded else { return }
    switch update {
    case .connection(let connection):
      self.connection = connection
      // What happened meanwhile comes with the pages, which are read again now.
      if connection == .online {
        ratings = [:]
        Task { if let software = try? await core.serverSoftware() { self.software = software } }
      }
      if connection == .signedOut { signedOut(self) }
    case .live(let live): follow(live)
    case .songs(let songs, let missing): follow(songs, missing: missing)
    case .volume(let level, let muted): follow(volume: level, isMuted: muted)
    case .readPageAgain: changes += 1
    case .versions(let versions): self.versions = versions
    // The queue and Skip Album still go by the live view.
    case .pressed: break
    case .rated(let albumID, let rating):
      ratings[albumID] = rating
      // Best New and an artist's mean go by the stars.
      changes += 1
    case .colour(let colour): theme.take(colour)
    case .notice(.disliked(let albumID)): confirmDislike(of: albumID)
    case .notice(let notice):
      switch notice {
      // These are no answer to a press of the player.
      case .skipped, .notRated: break
      case .notAdded: queue.notAdded()
      default: giveUp()
      }
      say(Words.of(notice))
    case .queues(let queues): self.queues = queues
    }
  }

  /// The user has had the time to read it.
  func heard(_ what: Said) {
    guard said == what else { return }
    said = nil
    reading?.cancel()
  }

  /// It goes by itself, also while no window is there to show it.
  func say(_ words: String) {
    saidBefore += 1
    let what = Said(words: words, number: saidBefore)
    said = what
    reading?.cancel()
    reading = Task { [weak self, wait] in
      do { try await wait(Self.readingTime) } catch { return }
      self?.heard(what)
    }
  }

  // MARK: Pages

  /// Reads what a page shows and keeps it. A read that fails leaves what is there, unless it is gone from the library.
  /// With `start`, a place that has nothing yet gets the beginning of the list first (REQ-BRW-10).
  func read<Value>(
    _ place: ReferenceWritableKeyPath<PageMemory, Read<Value>>,
    start: ((any SegnoCoreProtocol) async throws -> ListStart<Value>)? = nil,
    _ get: (any SegnoCoreProtocol) async throws -> Value
  ) async {
    if let start, pages[keyPath: place].value == nil {
      let asked = changes
      do {
        let first = try await start(core)
        guard !Task.isCancelled else { return }
        // The whole list came meanwhile: the beginning is of no use any more.
        guard pages[keyPath: place].value == nil else { return }
        pages[keyPath: place] = Read(
          value: first.value, change: first.isAll ? asked : nil, isStart: !first.isAll, total: first.total)
        if first.isAll { return }
      } catch {
        guard !Task.isCancelled, changes == asked, pages[keyPath: place].value == nil else { return }
        pages[keyPath: place] = Read(failure: Words.of(read: error))
        return
      }
    }
    let asked = changes
    do {
      let value = try await get(core)
      guard !Task.isCancelled else { return }
      pages[keyPath: place] = Read(value: value, change: asked)
    } catch {
      // After a change another read follows: the error of this one is old then.
      guard !Task.isCancelled, changes == asked,
        pages[keyPath: place].value == nil || error as? ReadError == .Gone
      else { return }
      pages[keyPath: place] = Read(failure: Words.of(read: error))
    }
  }

  /// ⌘R, Try Again on a page, or another day: the page in front is read at once, also over a read that hangs, the others
  /// when they are shown.
  func refresh() {
    changes += 1
    refreshed = changes
  }

  /// All a page says about colour (REQ-COL-01). Beneath Now Playing it waits.
  func showing(_ showing: Showing) {
    page = showing
    if !showsPlaying { core.showing(showing: showing) }
  }

  /// Now Playing has the colour of the album that plays.
  func showing(nowPlaying isShown: Bool) {
    guard isShown != showsPlaying else { return }
    showsPlaying = isShown
    core.showing(showing: isShown ? .playing : page)
  }

  // MARK: What is on

  var current: OnNow.Song? { on.song }
  /// The album of the song that is on.
  var currentAlbumID: String? { on.albumID }
  /// Here or anywhere.
  var plays: Bool { on.plays }
  var output: Device? { on.output }
  var playingArtistID: String? { on.artistID }
  var playingPlaylistID: String? { on.playlistID }

  /// The album that plays, here or elsewhere, or was paused not long ago. Before the live view, the album says so itself.
  func isNowPlaying(_ album: Album) -> Bool {
    on.listed.map { $0.albumID == album.id } ?? (album.progress == .playing)
  }

  /// Home's Recently Played leaves it out (design guide §6): also the album of a queue that has been paused for long, and
  /// of a single song in the queue.
  func isInPlayer(_ album: Album) -> Bool { isNowPlaying(album) || album.id == currentAlbumID }

  func rating(of album: Album) -> UInt8 { ratings[album.id] ?? album.userRating }

  /// The part for the mark on its cover: playing comes before unfinished (design guide §4).
  func unfinished(_ album: Album) -> Double? {
    album.id == currentAlbumID || isNowPlaying(album) ? nil : AlbumFacts.heard(album)
  }

  /// Its name and what the marks on its cover say, for VoiceOver.
  func words(for album: Album) -> String {
    let rating = rating(of: album)
    let mark = album.id == currentAlbumID ? playingGlyph.words : unfinished(album).map(AlbumFacts.unfinished)
    return [album.name, mark, rating > 0 ? "Rated \(rating)" : nil].compactMap(\.self).joined(separator: ", ")
  }

  // MARK: Presses

  func rate(_ album: Album, _ rating: UInt8) {
    core.rate(albumId: album.id, rating: rating, was: self.rating(of: album))
  }

  func play() { start(.play) }

  func pause() { start(.pause) }

  /// A press that loads, plays or pauses: a searched song that still waits for its album comes too late then.
  func start(_ press: Press) {
    songPlay?.cancel()
    player.startsStation = nil
    core.press(press)
  }

  func play(album id: String, from index: UInt32 = 0, at positionMs: UInt64 = 0) {
    start(.load(what: .album(id: id), index: index, positionMs: positionMs))
  }

  /// The button of an album.
  func press(_ button: AlbumPlay, album id: String) {
    switch button {
    case .fromStart: play(album: id)
    case .resume(let point): play(album: id, from: point.index, at: point.positionMs)
    case .goOn: play()
    case .pause: pause()
    }
  }

  /// What ▶ on an album's cover does, the same in every view (REQ-BRW-04). The place of the album in the player is newer
  /// than its own.
  func coverPlay(of album: Album) -> AlbumPlay {
    AlbumPlay(isCurrent: isInPlayer(album), plays: plays, resume: album.resume)
  }

  func press(cover album: Album) {
    let play = coverPlay(of: album)
    if play != .pause { press(play, album: album.id) }
  }

  /// The ring round ▶, only while it goes on from where the album was left (design guide §4).
  func playRing(of album: Album) -> Double? {
    coverPlay(of: album).point == nil ? nil : AlbumFacts.part(of: album)
  }

  /// The button of an artist's page. An artist has no place to resume at.
  func press(_ button: AlbumPlay, artist id: String) {
    switch button {
    case .fromStart, .resume: play(artist: id)
    case .goOn: play()
    case .pause: pause()
    }
  }

  /// The button of a playlist's page and the first entry of its menu. A playlist has no place to resume at.
  func playlistPlay(of id: String) -> AlbumPlay {
    AlbumPlay(isCurrent: playingPlaylistID == id, plays: plays, resume: nil)
  }

  func press(_ button: AlbumPlay, playlist id: String) {
    switch button {
    case .fromStart, .resume: play(playlist: id)
    case .goOn: play()
    case .pause: pause()
    }
  }

  /// The playlist from the row at this place. A place the list does not have starts nothing.
  func play(place: Int, of page: PlaylistPage) {
    guard page.songs.indices.contains(place) else { return }
    play(playlist: page.playlist.id, from: UInt32(place))
  }

  /// The album, from this song.
  func play(song id: String, of page: AlbumPage) {
    guard let index = page.songs.firstIndex(where: { $0.id == id }) else { return }
    play(album: page.album.id, from: UInt32(index))
  }

  func play(artist id: String, order: ArtistOrder = .discography, shuffle: Bool = false) {
    start(.load(what: .artist(id: id, order: order, shuffle: shuffle), index: 0, positionMs: 0))
  }

  func playNext(artist id: String) {
    queue.playNext(.artist(id: id, order: .discography, shuffle: false))
  }

  func addToQueue(artist id: String) {
    queue.append(.artist(id: id, order: .discography, shuffle: false))
  }

  /// A search's song: its album from that song on, or the song alone. A later one takes the place of one that still
  /// waits for its album.
  func play(song: Song) {
    songPlay?.cancel()
    songIsNotForHere = false
    let alone = Load.songs(ids: [song.id], name: nil)
    songPlay = Task {
      var load = alone
      var index = 0
      if let albumID = song.albumId, let page = try? await core.album(id: albumID),
        let place = page.songs.firstIndex(where: { $0.id == song.id })
      {
        (load, index) = (.album(id: albumID), place)
      }
      guard !Task.isCancelled else { return }
      start(.load(what: load, index: UInt32(index), positionMs: 0))
      if songIsNotForHere { core.press(.pauseHere) }
    }
  }

  func play(playlist id: String, from index: UInt32 = 0) {
    start(.load(what: .playlist(id: id), index: index, positionMs: 0))
  }

  /// The songs in any order, as a queue of that order: it is not in shuffle mode.
  func shuffle(_ songIDs: [String], name: String) {
    guard !songIDs.isEmpty else { return }
    // Segno takes at most so many characters.
    let name = String(String.UnicodeScalarView(name.unicodeScalars.prefix(100)))
    start(.load(what: .songs(ids: songIDs.shuffled(), name: name), index: 0, positionMs: 0))
  }

  func playNext(_ songIDs: [String]) { queue.playNext(.ids(ids: songIDs)) }

  func addToQueue(_ songIDs: [String]) { queue.append(.ids(ids: songIDs)) }

  func playNext(album id: String) { queue.playNext(.album(id: id)) }

  func addToQueue(album id: String) { queue.append(.album(id: id)) }

  // MARK: The core

  func tryAgain() {
    core.connect()
  }

  /// The network came back, or this Mac woke up (REQ-SES-06).
  func woke() {
    core.woke()
    position.look()
  }

  /// This Mac is about to sleep. Silent at once, and it blocks until Segno has the place (REQ-DSK-06).
  func sleep() {
    Log.note("this Mac is about to sleep")
    // A searched song that still waits for its album would start after the sleep.
    songPlay?.cancel()
    // Before the core lets go, so that an edit that waited still goes out.
    queue.letGo()
    if !core.sleep(longestMs: Self.lastWordsMs) { Log.note("Segno did not take the place in time") }
  }

  /// From here on nothing the core still says counts. What is returned ends the core, and blocks until it has.
  func end() -> @Sendable () -> Void {
    hasEnded = true
    queue.letGo()
    return { [core] in
      if !core.quit(longestMs: Self.lastWordsMs) { Log.note("Segno did not confirm the end in time") }
    }
  }
}
