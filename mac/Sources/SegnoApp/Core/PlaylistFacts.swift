import Foundation
import SegnoClient

/// The playlist page's words, from Segno's playlist only.
enum PlaylistFacts {
  /// "11 songs · 48m · from 5 albums": the album count only when the songs are there and come from several. Before the
  /// playlist is read, what its stub knows.
  static func headerLine(_ page: PlaylistPage?, stub: PlaylistStub, spoken: Bool = false) -> String {
    guard let page else { return line(stub.songCount.map { counted($0, "song") }) }
    let albums = Set(page.songs.compactMap(\.albumId)).count
    return line(
      counted(page.playlist.songCount, "song"), runtime(ms: page.playlist.durationMs, spoken: spoken),
      albums > 1 ? "from \(albums) albums" : nil)
  }

  /// "9 songs · 47m", in a list of playlists.
  static func rowLine(_ playlist: Playlist, spoken: Bool = false) -> String {
    line(counted(playlist.songCount, "song"), runtime(ms: playlist.durationMs, spoken: spoken))
  }

  /// "Made by alice · updated a week ago", under the picture.
  static func madeBy(_ playlist: Playlist?, now: Date, calendar: Calendar = .current) -> String? {
    guard let playlist else { return nil }
    let updated = playlist.updatedAt.map { AlbumFacts.relative(Date(ms: $0), now: now, calendar: calendar) }
    if let owner = playlist.ownerName, !owner.isEmpty {
      return line("Made by \(owner)", updated.map { "updated \($0)" })
    }
    return updated.map { "Updated \($0)" }
  }

  /// A row of the list: its place counts, not its song, which may be there twice.
  struct Row: Identifiable {
    let place: Int
    let song: Song
    var id: Int { place }
  }

  static func rows(_ page: PlaylistPage) -> [Row] {
    page.songs.enumerated().map { Row(place: $0.offset, song: $0.element) }
  }

  /// Which of the selected places a double click or Return plays: the row that was clicked, else the first.
  static func activated(_ places: Set<Int>, clicked: Int?) -> Int? { clicked ?? places.min() }
}
