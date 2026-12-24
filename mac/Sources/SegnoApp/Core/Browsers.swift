import Foundation
import SegnoClient

// The Artists page's sections, filter and layout.

/// The artists under one of Segno's letters.
struct ArtistGroup: Equatable, Identifiable {
  /// Its place: a letter can come back.
  let id: Int
  let letter: String
  private(set) var artists: [Artist]

  /// In Segno's order; `filter` keeps those whose name or sort name has it, without regard to case or accents.
  static func of(_ artists: [Artist], filter: String) -> [ArtistGroup] {
    let needle = fold(filter.trimmingCharacters(in: .whitespaces))
    return artists.reduce(into: []) { groups, artist in
      guard needle.isEmpty || fold(artist.name).contains(needle) || fold(artist.sortName).contains(needle)
      else { return }
      if groups.last?.letter == artist.letter { return groups[groups.count - 1].artists.append(artist) }
      groups.append(ArtistGroup(id: groups.count, letter: artist.letter, artists: [artist]))
    }
  }

  /// The beginning of all artists (REQ-BRW-10).
  @concurrent
  nonisolated static func start(_ core: any SegnoCoreProtocol) async throws -> ListStart<[Artist]> {
    let start = try await core.artistsStart()
    return ListStart(start.artists, rows: start.artists.count, total: start.total)
  }

  /// For type-select: by the sort name, which the list's order follows.
  static func match(_ prefix: String, in groups: [ArtistGroup]) -> Artist? {
    let needle = fold(prefix)
    guard !needle.isEmpty else { return nil }
    return groups.lazy.flatMap(\.artists).first {
      fold($0.sortName.isEmpty ? $0.name : $0.sortName).hasPrefix(needle)
    }
  }
}

private let specialFolds: [Character: String] = [
  "ø": "o", "æ": "ae", "œ": "oe", "ł": "l", "đ": "d", "ð": "d", "þ": "th", "ß": "ss", "ı": "i",
]

/// Lower case without accents, and the letters that do not decompose mapped too ("Ø" to "o", "Æ" to "ae").
func fold(_ text: String) -> String {
  text.lowercased().folding(options: .diacriticInsensitive, locale: nil).reduce(into: "") { result, character in
    if let mapped = specialFolds[character] { result += mapped } else { result.append(character) }
  }
}

/// The Artists page of a page so many points wide.
struct ArtistsLayout: Equatable {
  static let recentCircle: CGFloat = 104
  static let rowCircle: CGFloat = 44

  let margin: CGFloat
  let contentWidth: CGFloat
  /// Recently Played: circles per page and the gap between them.
  let recentColumns: Int
  let recentGap: CGFloat
  /// All Artists: up to three columns of rows, 24 apart.
  let columns: Int

  init(width: CGFloat) {
    margin = PageMetrics.margin(width: width)
    contentWidth = max(width - 2 * margin, 200)
    // Each item is the circle with its name under it, 16 wider than the circle.
    (recentColumns, recentGap) = HomeLayout.fit(contentWidth, item: Self.recentCircle + 16, minGap: 4)
    columns = HomeLayout.rowColumns(contentWidth)
  }
}

enum ArtistFacts {
  /// The first two of Segno's genres.
  static func genreLine(_ genres: [String]) -> String { line(genres.prefix(2).map { $0 }) }
}
