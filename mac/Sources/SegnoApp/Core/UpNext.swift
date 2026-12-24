import CoreGraphics
import SegnoClient

/// The list of Now Playing: only the run that plays. That is the album, a whole playlist, or the
/// songs that stand alone between two albums.
struct UpNext {
  enum Kind: Equatable {
    /// "Album", "EP", "Live".
    case album(String)
    /// Whole, whatever albums are in it.
    case playlist
    case upNext
  }

  let kind: Kind
  let name: String?
  /// "2004", "12 songs · 30m".
  let year: Int32?
  let facts: String
  let rows: [QueueRow]
  /// The first song after the run, nil at the queue's end.
  let next: Int?

  /// `album` is the page of the album that plays, once it was read. A queue that is over stands at its first run.
  init(_ queue: QueueRows, current: Int?, playlist: String? = nil, album: Album? = nil) {
    let playlist = playlist.flatMap { $0.allSatisfy(\.isWhitespace) ? nil : $0 }
    if let playlist, !queue.songs.isEmpty {
      (kind, name, year, next) = (.playlist, playlist, nil, nil)
      facts = Self.facts(queue.songs.count, queue.songs.lengthMs)
      rows = queue.songs.map { QueueRow(id: .song($0.id), content: .single($0), songs: [$0.id]) }
      return
    }
    let all = queue.rows
    let place = current.flatMap { current in all.firstIndex { $0.id == .song(current) } } ?? 0
    let isEdge = { (row: QueueRow) in if case .album = row.content { true } else { false } }
    let isSingle = { (row: QueueRow) in if case .single = row.content { true } else { false } }
    guard all.indices.contains(place) else {
      (kind, name, year, facts, rows, next) = (.upNext, nil, nil, "", [], nil)
      return
    }
    if isSingle(all[place]) {
      let start = all[..<place].lastIndex { !isSingle($0) }.map { $0 + 1 } ?? 0
      let end = all[place...].firstIndex { !isSingle($0) } ?? all.count
      let songs = all[start..<end].compactMap { if case .single(let song) = $0.content { song } else { nil } }
      (kind, name, year) = (.upNext, nil, nil)
      facts = Self.facts(songs.count, songs.lengthMs)
      rows = Array(all[start..<end])
      next = all[end...].first?.songs.first
      return
    }
    let start = all[...place].lastIndex(where: isEdge) ?? place
    let end = all[(place + 1)...].firstIndex { isEdge($0) || isSingle($0) } ?? all.count
    guard case .album(let block) = all[start].content else {
      (kind, name, year, facts, rows, next) = (.upNext, nil, nil, "", [], nil)
      return
    }
    let page = album?.id == block.first.albumID ? album : nil
    kind = .album(AlbumFacts.kind(of: page?.releaseTypes ?? []) ?? "Album")
    name = block.first.song.flatMap { $0.albumName.isEmpty ? nil : $0.albumName }
    year = page.flatMap(AlbumFacts.year)
    // The whole album is as long as its page says.
    let whole = page.flatMap { Int($0.songCount) == block.songs.count && $0.durationMs > 0 ? $0.durationMs : nil }
    facts = Self.facts(block.songs.count, whole ?? block.songs.lengthMs)
    rows = Array(all[(start + 1)..<end])
    next = all[end...].first?.songs.first
  }

  private static func facts(_ songs: Int, _ ms: UInt64) -> String { line(counted(songs, "song"), runtime(ms: ms)) }

  var isAlbum: Bool { if case .album = kind { true } else { false } }

  /// "Live", "Playlist", "Up Next".
  var word: String {
    switch kind {
    case .album(let word): word
    case .playlist: "Playlist"
    case .upNext: "Up Next"
    }
  }

  var songs: Set<Int> { Set(rows.compactMap(\.id.song)) }

  /// The headers among its rows: the album itself is above the list.
  var headers: Set<QueueRowID> { Set(rows.map(\.id).filter { $0.song == nil }) }

  /// Of the highest number, over all discs.
  var digits: Int {
    let highest = rows.compactMap { if case .song(let song) = $0.content { song.song?.track } else { nil } }.max()
    return String(max(1, highest ?? 1)).count
  }

  /// The song that a drop at this row goes before: below the last one, the first after the run.
  func target(row offset: Int, dragging: Set<Int> = []) -> Int? {
    rows.dropFirst(max(0, offset)).lazy.compactMap(\.id.song).first { !dragging.contains($0) } ?? next
  }
}

extension Music {
  /// The run that plays now.
  func upNext(album: Album? = nil) -> UpNext {
    let playlist = live?.queue.flatMap { $0.playlistId == nil ? nil : $0.name }
    return UpNext(queue.rows, current: queue.current, playlist: playlist, album: album)
  }
}

/// How the rows fit. Songs have one height, whatever the album's length: a list that is too long scrolls (design guide §6).
struct UpNextFit: Equatable {
  static let row: CGFloat = 36
  /// With a cover.
  static let single: CGFloat = 48
  static let disc: CGFloat = 24
  /// Above every disc but the first.
  static let discGap: CGFloat = 16

  let song: CGFloat
  let scrolls: Bool
  /// Of every row, in order.
  let heights: [CGFloat]

  init(_ rows: [QueueRow], height: CGFloat) {
    let songs = rows.count { $0.id.song != nil }
    let discs = rows.count - songs
    let room = height - CGFloat(discs) * Self.disc - CGFloat(max(0, discs - 1)) * Self.discGap
    let isSingle = rows.contains { if case .single = $0.content { true } else { false } }
    let song = isSingle ? Self.single : Self.row
    self.song = song
    scrolls = height > 0 && CGFloat(songs) * song > room
    heights = rows.enumerated().map { index, row in
      row.id.song != nil ? song : Self.disc + (index == 0 ? 0 : Self.discGap)
    }
  }

  /// The room under the last row, so that a list scrolled to its end rests on the edge of a row, as at every other place.
  /// `room` is the list's height without its insets. The last row stays `clear` above its foot, and the room takes at least
  /// `least`.
  func endRoom(in room: CGFloat, clear: CGFloat, least: CGFloat) -> CGFloat {
    var shown: [CGFloat] = []
    var left = room
    for height in heights.reversed() {
      guard left - height >= clear else { break }
      left -= height
      shown.append(height)
    }
    while left < least, let top = shown.popLast() { left += top }
    return left
  }
}
