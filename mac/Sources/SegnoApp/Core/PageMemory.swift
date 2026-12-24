import Observation
import SegnoClient

/// What a page has read.
struct Read<Value> {
  var value: Value?
  /// Why there is none.
  var failure: String?
  /// `Music.changes` when it was asked for. Something may have changed since.
  var change: Int?
  /// `value` is only the beginning of a long list: the whole list takes its place (REQ-BRW-10).
  var isStart = false
  /// With `isStart`: how many there will be. Nil: Segno does not say.
  var total: Int?

  /// The count for the header of a list of which `shown` rows are there: all there will be (REQ-BRW-10).
  func count(shown: Int) -> Int? { isStart ? total : shown }
}

/// The beginning of a long list, as a page shows it until it has the whole one.
struct ListStart<Value> {
  let value: Value
  let total: Int?
  /// The library has no more than this: there is nothing left to read.
  let isAll: Bool

  /// `rows` are those in `value`.
  init(_ value: Value, rows: Int, total: UInt32?) {
    self.value = value
    self.total = total.map(Int.init)
    isAll = self.total.map { rows >= $0 } ?? false
  }
}

/// What the pages of one sign-in read last. A page that is shown again is there at once, and is read again only when
/// something changed (REQ-BRW-09).
@MainActor @Observable
final class PageMemory {
  // Home's four lists, each by itself: one that Segno cannot give does not empty the others.
  var recentAlbums = Read<[Album]>()
  var newAlbums = Read<[Album]>()
  var bestAlbums = Read<[Album]>()
  var playlists = Read<[Playlist]>()
  var recentArtists = Read<[Artist]>()
  var allArtists = Read<[Artist]>()
  private var albums: [AlbumOrder: Read<[AlbumGroup]>] = [:]
  private var album: [String: Read<AlbumPage>] = [:]
  private var artist: [String: Read<ArtistPage>] = [:]
  private var playlist: [String: Read<PlaylistPage>] = [:]
  private var search: [SearchKey: Read<Found>] = [:]
  /// Every letter typed is a search: only the last ones are kept.
  private static let searches = 20
  private var searched: [SearchKey] = []

  subscript(albums order: AlbumOrder) -> Read<[AlbumGroup]> {
    get { albums[order] ?? Read() }
    set { albums[order] = newValue }
  }

  subscript(album id: String) -> Read<AlbumPage> {
    get { album[id] ?? Read() }
    set { album[id] = newValue }
  }

  subscript(artist id: String) -> Read<ArtistPage> {
    get { artist[id] ?? Read() }
    set { artist[id] = newValue }
  }

  /// The first results of a search, or with another scope its Show All list.
  subscript(search key: SearchKey) -> Read<Found> {
    get { search[key] ?? Read() }
    set {
      if search[key] == nil { searched.append(key) }
      search[key] = newValue
      if searched.count > Self.searches { search[searched.removeFirst()] = nil }
    }
  }

  subscript(playlist id: String) -> Read<PlaylistPage> {
    get { playlist[id] ?? Read() }
    set { playlist[id] = newValue }
  }
}
