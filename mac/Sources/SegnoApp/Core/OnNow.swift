import Observation
import SegnoClient

/// What the pages say about the music that is on, here or on another device. Each part changes only when it is another one,
/// so an edit of the queue draws no page again.
@MainActor @Observable
final class OnNow {
  struct Song: Equatable {
    let songID: String
    let albumID: String?
  }

  struct Listed: Equatable {
    let albumID: String?
  }

  /// The song at the queue's place. This Mac is ahead of Segno's view while it changes the song. A queue that ran to its
  /// end has none, unless it plays again here or a DJ is about to go on.
  private(set) var song: Song?
  /// Of that song. It stays from one song of an album to the next.
  private(set) var albumID: String?
  /// What this Mac does is newer than what Segno says of it.
  private(set) var plays = false
  /// The device the music comes from, or came from last, when it is another one than this Mac.
  private(set) var output: Device?
  /// Segno names only one for the song that plays, and only for its own current song.
  private(set) var artistID: String?
  /// The playlist the live queue came from.
  private(set) var playlistID: String?
  /// The album that plays, as Segno names it. Nil before the live view.
  private(set) var listed: Listed?

  func follow(_ live: Live?, ownDevice: String) {
    let queue = live?.queue
    let song = live.flatMap(Self.song)
    set(\.song, song)
    set(\.albumID, song?.albumID)
    set(\.plays, live?.here?.playing ?? (queue?.state == .playing))
    set(\.output, live.flatMap { Self.output($0, ownDevice: ownDevice) })
    set(\.artistID, queue?.now.flatMap { now in song != nil && now.albumId == song?.albumID ? now.artistId : nil })
    set(\.playlistID, song == nil ? nil : queue?.playlistId)
    set(\.listed, live.map { Listed(albumID: $0.nowPlayingAlbumId) })
  }

  private func set<Value: Equatable>(_ part: ReferenceWritableKeyPath<OnNow, Value>, _ value: Value) {
    if self[keyPath: part] != value { self[keyPath: part] = value }
  }

  private static func song(_ live: Live) -> Song? {
    guard let queue = live.queue, !queue.finished || live.here != nil || live.nextStation != nil else { return nil }
    let index = Int(live.here?.index ?? queue.currentIndex)
    guard let songID = live.here?.songId ?? queue.now?.songId else { return nil }
    // While a DJ takes the album that was heard out of the queue, the place may still count it (as in `LiveQueue`).
    let place = queue.items.nearest(to: index) { $0 == songID }
    let albumID = place.flatMap { queue.albumIds.indices.contains($0) ? queue.albumIds[$0] : nil }
    return Song(songID: songID, albumID: albumID ?? (queue.now?.songId == songID ? queue.now?.albumId : nil))
  }

  private static func output(_ live: Live, ownDevice: String) -> Device? {
    guard live.here == nil, let id = live.queue?.holderId ?? live.playTargetId, id != ownDevice else { return nil }
    return live.devices.first { $0.id == id }
  }
}
