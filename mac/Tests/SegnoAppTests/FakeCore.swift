import Foundation
import SegnoClient
import Synchronization

@testable import SegnoApp

/// A core that notes what is asked of it, and answers from `library`.
final class FakeCore: SegnoCore, @unchecked Sendable {
  struct Library {
    var albums: [SortedAlbum] = []
    var pages: [String: AlbumPage] = [:]
    var playlists: [Playlist] = []
    /// False: the playlist is another version by now.
    var deletes = true
    var artists: [Artist] = []
    /// `firstAlbums` of an order that has its own.
    var first: [AlbumOrder: [Album]] = [:]
    var found: Found?
    /// Show All's answers by their offset.
    var more: [UInt32: Found] = [:]
    var stations: [Station] = []
    /// The file of every cover.
    var cover: String?
    var coversTake = Duration.zero
    var coversAsked = 0
    var error: ReadError?
    /// How long an answer takes.
    var takes = Duration.zero
    /// The whole of a long list waits until this is false.
    var holdsWhole = false
    var holdsStart = false
    var startError: ReadError?
    var wholeError: ReadError?
  }

  /// As many as the core's beginning of a long list has.
  static let startCount = 120

  let library = Mutex(Library())
  /// The core's clock.
  let time = Mutex<UInt64>(0)
  let presses = Mutex<[Press]>([])
  private let note: @Sendable (String) -> Void

  init(_ note: @escaping @Sendable (String) -> Void) {
    self.note = note
    super.init(noHandle: NoHandle())
  }

  required init(unsafeFromHandle handle: UInt64) {
    note = { _ in }
    super.init(unsafeFromHandle: handle)
  }

  private func answer<Value>(_ get: (Library) -> Value?) async throws -> Value {
    let (value, error, takes) = library.withLock { (get($0), $0.error, $0.takes) }
    try? await Task.sleep(for: takes)
    if let error { throw error }
    guard let value else { throw ReadError.Gone }
    return value
  }

  /// Waits while `isHeld`, then fails with `failure`.
  private func held(
    _ isHeld: KeyPath<Library, Bool> & Sendable, _ failure: KeyPath<Library, ReadError?> & Sendable
  ) async throws {
    // As the core's answers, which a cancelled task does not end.
    while library.withLock({ $0[keyPath: isHeld] }) {
      await Task.detached { try? await Task.sleep(for: .milliseconds(5)) }.value
    }
    if let error = library.withLock({ $0[keyPath: failure] }) { throw error }
  }

  override func albumsStart(order: AlbumOrder, zone: Zone) async throws -> AlbumsStart {
    note("albums start \(order)")
    try await held(\.holdsStart, \.startError)
    return try await answer {
      AlbumsStart(
        albums: Array($0.albums.prefix(Self.startCount)), total: order == .played ? nil : UInt32($0.albums.count))
    }
  }

  override func artistsStart() async throws -> ArtistsStart {
    note("artists start")
    try await held(\.holdsStart, \.startError)
    return try await answer {
      ArtistsStart(artists: Array($0.artists.prefix(Self.startCount)), total: UInt32($0.artists.count))
    }
  }

  override func albums(order: AlbumOrder, zone: Zone) async throws -> [SortedAlbum] {
    note("albums \(order)")
    try await held(\.holdsWhole, \.wholeError)
    return try await answer(\.albums)
  }

  override func album(id: String) async throws -> AlbumPage {
    note("album \(id)")
    return try await answer { $0.pages[id] }
  }

  override func firstAlbums(order: AlbumOrder, count: UInt32) async throws -> [Album] {
    note("first \(order) \(count)")
    return try await answer { $0.first[order] ?? $0.albums.prefix(Int(count)).map(\.album) }
  }

  override func playlists() async throws -> [Playlist] {
    note("playlists")
    return try await answer(\.playlists)
  }

  override func artists() async throws -> [Artist] {
    note("artists")
    try await held(\.holdsWhole, \.wholeError)
    return try await answer(\.artists)
  }

  override func recentArtists(count: UInt32) async throws -> [Artist] {
    note("recent artists \(count)")
    return try await answer { Array($0.artists.prefix(Int(count))) }
  }

  override func deletePlaylist(id: String, version: UInt64) async throws -> Bool {
    note("delete \(id) \(version)")
    return try await answer { $0.deletes }
  }

  override func saveQueue(name: String, queueId: String) async throws -> Playlist {
    note("save \(name) of \(queueId)")
    return try await answer { _ in
      Playlist(
        id: "new", name: name, comment: nil, songCount: 0, durationMs: 0, cover: nil, accent: nil, ownerId: nil,
        ownerName: nil, readOnly: false, version: 1, updatedAt: nil, mosaic: [])
    }
  }

  override func search(text: String) async throws -> Found {
    note("search \(text)")
    return try await answer(\.found)
  }

  override func searchMore(text: String, kind: FoundKind, offset: UInt32, count: UInt32) async throws -> Found {
    note("more \(text) \(kind) \(offset)")
    return try await answer { $0.more[offset] }
  }

  override func playlist(id: String) async throws -> PlaylistPage {
    note("playlist \(id)")
    throw ReadError.Gone
  }

  override func cover(cover: Cover, pixels: UInt32, again: Bool) async throws -> String {
    let (file, takes) = library.withLock { library in
      library.coversAsked += 1
      return (library.cover, library.coversTake)
    }
    try? await Task.sleep(for: takes)
    guard let file else { throw ReadError.NoAnswer }
    note("cover \(cover.id) \(pixels)")
    return file
  }

  override func press(press: Press) -> UInt64 {
    note("\(press)")
    return presses.withLock {
      $0.append(press)
      return UInt64($0.count)
    }
  }

  override func rate(albumId: String, rating: UInt8, was: UInt8) { note("rate \(albumId) \(was) to \(rating)") }

  override func showing(showing: Showing) { note("\(showing)") }

  override func steadyNow() -> UInt64 { time.withLock { $0 } }

  override func volume(level: Double, muted: Bool) { note("volume \(level)\(muted ? " muted" : "")") }

  override func stations() async throws -> [Station] {
    note("stations")
    return try await answer(\.stations)
  }

  override func undoDislike(station: String, albumId: String) async throws {
    note("undo \(albumId) on \(station)")
    _ = try await answer { _ in true }
  }

  override func serverSoftware() async throws -> Software { Software(name: "Segno", version: "0.41.0") }

  override func connect() { note("connect") }

  override func woke() { note("woke") }

  override func sleep(longestMs: UInt32) -> Bool {
    note("sleep \(longestMs)")
    return true
  }

  override func quit(longestMs: UInt32) -> Bool {
    // It blocks, so the window would stand still (REQ-LIB-04).
    note(Thread.isMainThread ? "quit on the main thread" : "quit")
    return true
  }
}

final class Notes: Sendable {
  private let notes = Mutex<[String]>([])
  var all: [String] { notes.withLock { $0 } }

  func note(_ what: String) { notes.withLock { $0.append(what) } }
}
