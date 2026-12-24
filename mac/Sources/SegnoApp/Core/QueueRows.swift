import SegnoClient

/// A song of the live queue. It stays the same one while the queue changes around it, and the same song twice is two.
struct QueueSong: Identifiable, Equatable {
  let id: Int
  let songID: String
  let albumID: String?
  /// Nil until the core has read it, and when it is gone.
  var song: Song?
  /// From the library.
  var isGone = false

  var title: String { song?.title ?? (isGone ? "Unknown Song" : "") }
}

/// A row's tag in the list's selection.
enum QueueRowID: Hashable {
  /// Headers go by their first song.
  case album(Int)
  case disc(Int)
  case song(Int)

  var song: Int? { if case .song(let id) = self { id } else { nil } }
}

/// The songs of one album that follow each other in the queue, under a header (REQ-QUE-02).
struct QueueBlock: Equatable {
  let songs: [QueueSong]
  let discs: [Disc]

  struct Disc: Equatable {
    let section: DiscSection
    let songs: [QueueSong]
  }

  init(_ songs: [QueueSong]) {
    self.songs = songs
    discs = songs.chunked { max(1, $0.song?.disc ?? 1) }.enumerated().map { index, songs in
      let title = songs.lazy.compactMap { $0.song?.discSubtitle }.first { !$0.isEmpty }
      return Disc(
        section: DiscSection(
          number: max(1, songs[0].song?.disc ?? 1), title: title, durationMs: songs.lengthMs, songs: [], id: index),
        songs: songs)
    }
  }

  var first: QueueSong { songs[0] }
  /// None when a disc would get a second one, as with Shuffle.
  var hasDiscHeadings: Bool {
    let sections = discs.map(\.section)
    return DiscSection.haveHeadings(sections) && Set(sections.map(\.number)).count == sections.count
  }
  var title: String {
    guard let song = first.song else { return first.isGone ? "Unknown Album" : "" }
    return song.albumName.isEmpty ? "Unknown Album" : song.albumName
  }

  /// "Iced Earth · 2004 · 1h 19m". A song's year may be another one than the album's, so without that there is none.
  func line(year: Int32?) -> String {
    SegnoApp.line(artist, year.map(String.init), length)
  }

  var artist: String { first.song?.albumArtistName ?? "" }
  var length: String? { runtime(ms: songs.lengthMs) }
}

extension [QueueSong] {
  var lengthMs: UInt64 { reduce(0) { $0 + ($1.song?.durationMs ?? 0) } }
}

extension Array {
  /// Neighbours with the same mark stay together.
  fileprivate func chunked(by mark: (Element) -> some Equatable) -> [[Element]] {
    reduce(into: []) { chunks, element in
      if let last = chunks.last?.last, mark(last) == mark(element) {
        chunks[chunks.count - 1].append(element)
      } else {
        chunks.append([element])
      }
    }
  }
}

struct QueueRow: Identifiable, Equatable {
  enum Content: Equatable {
    case album(QueueBlock)
    case disc(DiscSection)
    /// Under its album's header.
    case song(QueueSong)
    /// With its own cover.
    case single(QueueSong)
  }

  let id: QueueRowID
  let content: Content
  /// What it stands for: a header for all its songs.
  let songs: [Int]
}

/// The queue as the rows of a list, and which songs the rows stand for (REQ-QUE-02, 03). A
/// header is a row of its own, and selected exactly while all its songs are.
struct QueueRows: Equatable {
  let songs: [QueueSong]
  let rows: [QueueRow]
  let headers: [QueueRowID: [Int]]

  init(_ songs: [QueueSong] = []) {
    self.songs = songs
    var rows: [QueueRow] = []
    var headers: [QueueRowID: [Int]] = [:]
    func add(_ header: QueueRowID, _ content: QueueRow.Content, _ songs: [QueueSong]) {
      let ids = songs.map(\.id)
      rows.append(QueueRow(id: header, content: content, songs: ids))
      headers[header] = ids
    }
    // Which songs form a block is the core's to say.
    for part in songs.isEmpty ? [] : queueParts(albumIds: songs.map(\.albumID)) {
      let part = (isAlbum: part.isAlbum, songs: Array(songs[Int(part.start)..<Int(part.start + part.count)]))
      guard part.isAlbum else {
        rows += part.songs.map { QueueRow(id: .song($0.id), content: .single($0), songs: [$0.id]) }
        continue
      }
      let block = QueueBlock(part.songs)
      add(.album(block.first.id), .album(block), block.songs)
      let hasDiscHeadings = block.hasDiscHeadings
      for disc in block.discs {
        if hasDiscHeadings { add(.disc(disc.songs[0].id), .disc(disc.section), disc.songs) }
        rows += disc.songs.map { QueueRow(id: .song($0.id), content: .song($0), songs: [$0.id]) }
      }
    }
    self.rows = rows
    self.headers = headers
  }

  var ids: [Int] { songs.map(\.id) }

  func inOrder(_ ids: Set<Int>) -> [Int] { songs.lazy.map(\.id).filter(ids.contains) }

  /// The songs that rows stand for, in the queue's order.
  func songs(of rows: Set<QueueRowID>) -> [Int] {
    inOrder(rows.reduce(into: []) { songs, row in songs.formUnion(row.song.map { [$0] } ?? headers[row] ?? []) })
  }

  func block(of header: QueueRowID) -> QueueBlock? {
    rows.first { $0.id == header }.flatMap { if case .album(let block) = $0.content { block } else { nil } }
  }

  // MARK: Selection

  /// `drawn` are the headers that the list shows, nil for all of them. One that it does not show would come back missing,
  /// as if it had been taken out of the selection.
  private func headers(_ drawn: Set<QueueRowID>?) -> [QueueRowID: [Int]] {
    drawn.map { drawn in headers.filter { drawn.contains($0.key) } } ?? headers
  }

  /// The rows that are selected for these songs.
  func selection(of songs: Set<Int>, drawn: Set<QueueRowID>? = nil) -> Set<QueueRowID> {
    guard !songs.isEmpty else { return [] }
    return headers(drawn).reduce(into: Set(songs.map(QueueRowID.song))) { rows, header in
      if header.value.allSatisfy(songs.contains) { rows.insert(header.key) }
    }
  }

  /// The songs that a selection made in the list means, after `previous`. A header that was picked without any of its songs
  /// brings them all, also when it was selected already. One that was taken out takes them along. A range that ends inside a
  /// block keeps the songs it covers.
  func songs(selecting rows: Set<QueueRowID>, after previous: Set<QueueRowID>, drawn: Set<QueueRowID>? = nil) -> Set<
    Int
  > {
    let picked = Set(rows.compactMap(\.song))
    let new = picked.subtracting(previous.compactMap(\.song))
    var (songs, dropped) = (picked, Set<Int>())
    for (header, own) in headers(drawn) {
      if rows.contains(header) {
        let other = previous.contains(header) ? picked : new
        if !own.contains(where: other.contains) { songs.formUnion(own) }
      } else if previous.contains(header), own.allSatisfy(picked.contains) {
        dropped.formUnion(own)
      }
    }
    return songs.subtracting(dropped)
  }

  /// The header that these rows are: they stand for exactly its songs. An album before its discs.
  func header(standingFor rows: Set<QueueRowID>, drawn: Set<QueueRowID>? = nil) -> QueueRowID? {
    let songs = songs(of: rows)
    let own = headers(drawn)
    let fitting = rows.filter { own[$0] == songs }
    return fitting.first { if case .album = $0 { true } else { false } } ?? fitting.first
  }

  // MARK: Dropping

  /// The song that a drop at this row goes before: the next one that is not dragged itself, so a drop inside the dragged
  /// songs changes nothing. Nil: the end.
  func target(row offset: Int, dragging: Set<Int> = []) -> Int? {
    rows.dropFirst(max(0, offset)).lazy.compactMap(\.id.song).first { !dragging.contains($0) }
  }
}

/// Songs dragged to another place: they move as one block, in the queue's order (§7.9.6).
struct BlockMove: Equatable {
  let indices: [Int]
  /// Where the first of them ends up.
  let to: Int
  let order: [Int]

  /// `target` is the song they go before, nil for the end. When it moves too, the next one that stays counts. Nil when
  /// nothing changes.
  init?(_ songs: Set<Int>, before target: Int?, in order: [Int]) {
    indices = order.indices.filter { songs.contains(order[$0]) }
    var gap = order.count
    if let target {
      guard let place = order.firstIndex(of: target) else { return nil }
      gap = place
    }
    to = order[..<gap].count { !songs.contains($0) }
    var moved = order.filter { !songs.contains($0) }
    moved.insert(contentsOf: indices.map { order[$0] }, at: to)
    self.order = moved
    if moved == order { return nil }
  }
}
