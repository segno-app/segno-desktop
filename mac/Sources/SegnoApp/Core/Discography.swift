import Foundation
import SegnoClient

/// The artist page's list and words: Segno says which section a release is in.
enum Discography {
  static let groupedKey = "group-discography-by-type"

  /// In the order of the page (design guide §8).
  static let sections: [SegnoClient.Section] = [
    .albums, .eps, .singles, .live, .compilations, .soundtracks, .remixes, .demos, .bootlegs, .interviews, .appearsOn,
  ]

  struct Shelf: Equatable, Identifiable {
    /// Nil for the one list of all.
    let section: SegnoClient.Section?
    let albums: [Album]
    var id: String { title }

    var title: String {
      switch section {
      case nil: "Releases"
      case .albums: "Albums"
      case .eps: "EPs"
      case .singles: "Singles"
      case .live: "Live"
      case .compilations: "Compilations"
      case .soundtracks: "Soundtracks"
      case .remixes: "Remixes"
      case .demos: "Demos"
      case .bootlegs: "Bootlegs"
      case .interviews: "Interviews"
      case .appearsOn: "Appears On"
      }
    }
  }

  /// Only those with albums. Within each, Segno's order (oldest first) or its reverse. Without groups one list by year, with
  /// the albums the artist appears on among the others.
  static func shelves(of albums: [Album], newestFirst: Bool, grouped: Bool) -> [Shelf] {
    guard grouped else {
      let sorted = albums.enumerated().sorted {
        (AlbumFacts.year(of: $0.element) ?? .min, $0.offset) < (AlbumFacts.year(of: $1.element) ?? .min, $1.offset)
      }.map(\.element)
      return albums.isEmpty ? [] : [Shelf(section: nil, albums: newestFirst ? sorted.reversed() : sorted)]
    }
    return sections.compactMap { section in
      let own = albums.filter { $0.section == section }
      return own.isEmpty ? nil : Shelf(section: section, albums: newestFirst ? own.reversed() : own)
    }
  }

  /// Under the artist's picture, each left out when Segno has no value.
  static func facts(_ artist: Artist?, now: Date, calendar: Calendar = .current) -> Facts {
    guard let artist else { return Facts() }
    let rows = [
      ("Songs", artist.songCount > 0 ? "\(artist.songCount)" : nil),
      ("Plays", AlbumFacts.plays(artist.playCount, last: artist.lastPlayedAt, now: now, calendar: calendar)),
      ("Rating", meanRating(artist.meanRating)),
    ]
    return Facts(
      tags: artist.genres,
      rows: rows.compactMap { label, value in value.map { Facts.Row(label: label, value: $0) } })
  }

  /// "★ 4.0", the mean of the rated albums.
  static func meanRating(_ mean: Double?) -> String? {
    guard let mean, mean > 0 else { return nil }
    return "★ " + mean.formatted(.number.precision(.fractionLength(1)).locale(Locale(identifier: "en_US")))
  }

  /// Under a row's title: the length, before it the artist of an album they only appear on, and after it what kind of
  /// release it is where no heading says so.
  static func rowLine(_ album: Album, grouped: Bool, spoken: Bool = false) -> String {
    line(
      album.section == .appearsOn ? album.artistName : nil, runtime(ms: album.durationMs, spoken: spoken),
      grouped ? nil : kind(album.section))
  }

  /// Nil for an album.
  private static func kind(_ section: SegnoClient.Section) -> String? {
    switch section {
    case .albums: nil
    case .eps: "EP"
    case .singles: "Single"
    case .live: "Live"
    case .compilations: "Compilation"
    case .soundtracks: "Soundtrack"
    case .remixes: "Remix"
    case .demos: "Demo"
    case .bootlegs: "Bootleg"
    case .interviews: "Interview"
    case .appearsOn: "Appears On"
    }
  }
}

/// An artist's ways to play, as the menu and the button offer them (design guide §8).
enum ArtistWay: CaseIterable {
  case play, newest, best, shuffle

  var title: String {
    switch self {
    case .play: "Play"
    case .newest: "Play Newest"
    case .best: "Play Best Rated"
    case .shuffle: "Shuffle"
    }
  }

  var symbol: String {
    switch self {
    case .play: "play"
    case .newest: "sparkles"
    case .best: "star"
    case .shuffle: "shuffle"
    }
  }

  var order: ArtistOrder {
    switch self {
    case .play, .shuffle: .discography
    case .newest: .newest
    case .best: .best
    }
  }
}

extension Music {
  func play(_ way: ArtistWay, artist id: String) {
    play(artist: id, order: way.order, shuffle: way == .shuffle)
  }
}
