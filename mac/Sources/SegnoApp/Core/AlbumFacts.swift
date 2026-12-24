import Foundation
import SegnoClient

/// The words and numbers of an album (REQ-BRW-04). All apps share the facts (design guide §8).
enum AlbumFacts {
  /// The one an album is known by: of its first release, not of this copy.
  static func year(of album: Album) -> Int32? { album.originalYear ?? album.year }

  /// The part of an unfinished album that is worth a mark. Nil below a tenth: that is a few minutes (design guide §4).
  static func heard(_ album: Album) -> Double? { part(of: album).flatMap { $0 >= 0.1 ? $0 : nil } }

  /// The mark in words.
  static func unfinished(_ part: Double) -> String { "Unfinished, \(Int((part * 100).rounded())) %" }

  /// How much of an unfinished album was heard, from 0 to 1.
  static func part(of album: Album) -> Double? {
    guard let point = album.resume, album.songCount > 0 else { return nil }
    let song = point.songDurationMs > 0 ? min(Double(point.positionMs) / Double(point.songDurationMs), 1) : 0
    return min((Double(point.index) + song) / Double(album.songCount), 1)
  }

  /// "Epica · 2021", under a tile's name.
  static func tileLine(_ album: Album) -> String { line(album.artistName, year(of: album).map(String.init)) }

  /// "EP · 2019 · CD · Deluxe Edition · 5 songs · 18m". Before the album is read, what its stub knows.
  static func headerLine(_ album: Album?, stub: AlbumStub, spoken: Bool = false) -> String {
    guard let album else {
      return line(stub.year.map(String.init), stub.songCount.map { counted($0, "song") })
    }
    return line(
      kind(of: album.releaseTypes), year(of: album).map(String.init), album.media, album.editionTitle,
      counted(album.songCount, "song"), runtime(ms: album.durationMs, spoken: spoken))
  }

  /// What a release is when it is no plain album. One that is also something else, like a live album, is called by that.
  static func kind(of releaseTypes: [String]) -> String? {
    let types = Set(releaseTypes.map { $0.trimmingCharacters(in: .whitespaces).lowercased() })
    let special = [
      ("live", "Live"), ("compilation", "Compilation"), ("soundtrack", "Soundtrack"), ("anthology", "Anthology"),
    ]
    if let word = special.first(where: { types.contains($0.0) })?.1 { return word }
    guard types.isSubset(of: ["ep", "single"]) else { return nil }
    return types.contains("ep") ? "EP" : types.contains("single") ? "Single" : nil
  }

  /// Under the cover, in the order of the design guide (§8), without those Segno does not know. The genres come first.
  static func facts(_ album: Album?, now: Date, calendar: Calendar = .current) -> Facts {
    guard let album else { return Facts() }
    let added = album.createdAt.map { ms in
      let parts = calendar.gregorian.dateComponents([.month, .year], from: Date(ms: ms))
      return "\(EnglishMonth.short(parts.month ?? 1)) \(parts.year ?? 0)"
    }
    let rows = [
      ("Edition", album.editionYear.flatMap { $0 == year(of: album) ? nil : String($0) }), ("Added", added),
      ("Label", album.recordLabel),
      ("Catalogue", album.catalogNumber), ("Format", album.audioFormat),
      ("Plays", plays(album.playCount, last: album.lastListenedAt, now: now, calendar: calendar)),
    ]
    return Facts(
      tags: album.genres,
      rows: rows.compactMap { label, value in
        value.flatMap { $0.isEmpty ? nil : Facts.Row(label: label, value: $0) }
      })
  }

  /// "3 · last 2 days ago".
  static func plays(_ count: UInt32, last: UInt64?, now: Date, calendar: Calendar = .current) -> String? {
    guard count > 0 else { return nil }
    return line("\(count)", last.map { "last \(relative(Date(ms: $0), now: now, calendar: calendar))" })
  }

  /// "today", "yesterday", "3 days ago", "2 weeks ago", then "in March", with the year when it is another one.
  static func relative(_ date: Date, now: Date, calendar: Calendar = .current) -> String {
    let calendar = calendar.gregorian
    let days =
      calendar.dateComponents(
        [.day], from: calendar.startOfDay(for: min(date, now)), to: calendar.startOfDay(for: now)
      ).day ?? 0
    switch days {
    case ..<1: return "today"
    case 1: return "yesterday"
    case 2..<7: return "\(days) days ago"
    case 7..<14: return "a week ago"
    case 14..<30: return "\(days / 7) weeks ago"
    default:
      let month = EnglishMonth.name(calendar.component(.month, from: date))
      let year = calendar.component(.year, from: date)
      return year == calendar.component(.year, from: now) ? "in \(month)" : "in \(month) \(year)"
    }
  }

  /// When an unfinished album was left, at the start of a line: "Just now", "5 minutes ago", "Yesterday".
  static func left(_ point: ResumePoint, now: Date, calendar: Calendar = .current) -> String? {
    QueueFacts.time(point.updatedAt, now: now, calendar: calendar).map { $0.prefix(1).uppercased() + $0.dropFirst() }
  }

  /// At the end of a song's row: its length, or "0:58 of 3:22" where the music stopped, from its first second on.
  static func length(of song: Song, left: LeftAt?) -> String {
    guard let left, left.songID == song.id, left.positionMs >= 1_000 else { return songLength(ms: song.durationMs) }
    return "\(clock(ms: left.positionMs)) of \(songLength(ms: left.durationMs > 0 ? left.durationMs : song.durationMs))"
  }
}

/// The place in a song at which the music stopped (design guide §6).
struct LeftAt: Equatable {
  let songID: String
  let positionMs: UInt64
  /// 0 when it is not known.
  let durationMs: UInt64
}

extension LeftAt {
  init(_ point: ResumePoint) {
    self.init(songID: point.songId, positionMs: point.positionMs, durationMs: point.songDurationMs)
  }
}

/// What stands under a detail page's picture, each fact once on the page.
struct Facts: Equatable {
  struct Row: Hashable {
    let label: String
    let value: String
  }

  var tags: [String] = []
  var rows: [Row] = []
}

/// What the button of an album does (REQ-BRW-04).
enum AlbumPlay: Equatable {
  case fromStart
  /// From where the album was left.
  case resume(ResumePoint)
  /// It is the live queue's album already.
  case goOn, pause

  init(isCurrent: Bool, plays: Bool, resume: ResumePoint?) {
    self = isCurrent ? (plays ? .pause : .goOn) : resume.map(Self.resume) ?? .fromStart
  }

  var title: String {
    switch self {
    case .fromStart: "Play"
    case .resume(let point): "Resume Song \(point.index + 1)"
    case .goOn: "Resume"
    case .pause: "Pause"
    }
  }

  /// Where the album was left, while a press goes on from there.
  var point: ResumePoint? { if case .resume(let point) = self { point } else { nil } }

  /// Without the number of the song.
  var shortTitle: String {
    if case .resume = self { "Resume" } else { title }
  }

  /// On a cover, where ▶ does nothing while the album plays (design guide §4, 8).
  var coverTitle: String { self == .pause ? "Play" : title }

  var glyph: String { self == .pause ? "pause.fill" : "play.fill" }

  var help: String {
    switch self {
    case .fromStart: "Play the album"
    case .pause: "Pause the album"
    case .resume, .goOn: "Continue where it stopped"
    }
  }
}

/// The songs of one disc, in the album's order.
struct DiscSection: Equatable, Identifiable {
  let number: UInt32
  let title: String?
  let durationMs: UInt64
  private(set) var songs: [Song]
  let id: Int

  static func of(_ page: AlbumPage) -> [DiscSection] {
    page.songs.reduce(into: []) { sections, song in
      let number = max(1, song.disc ?? 1)
      if sections.last?.number == number { return sections[sections.count - 1].songs.append(song) }
      let disc = page.album.discs.first { max(1, $0.number) == number }
      let title = [disc?.title, song.discSubtitle].lazy.compactMap(\.self).first { !$0.isEmpty }
      sections.append(
        DiscSection(
          number: number, title: title, durationMs: disc?.durationMs ?? 0, songs: [song], id: sections.count))
    }
  }

  /// One disc without a name needs no heading.
  static func haveHeadings(_ sections: [DiscSection]) -> Bool {
    sections.count > 1 || sections.contains { $0.title != nil }
  }
}

extension AlbumPage {
  /// The artist's albums around this one: all of the artist's own, in the order of the artist page.
  func neighbour(_ direction: Int, in artist: ArtistPage?, grouped: Bool) -> Album? {
    let own = artist?.albums.filter { $0.section != .appearsOn } ?? []
    let shelf = Discography.shelves(of: own, newestFirst: false, grouped: grouped).flatMap(\.albums)
    guard let place = shelf.firstIndex(where: { $0.id == album.id }) else { return nil }
    return shelf.indices.contains(place + direction) ? shelf[place + direction] : nil
  }
}

extension Album {
  /// Whom Show Artist and Up a Level lead to.
  var artist: ArtistStub? { artists.first.map { ArtistStub(id: $0.id, name: $0.name) } }

  /// Who performs a song of it, when the album does not say.
  func performer(of song: Song) -> String? { isCompilation && !song.artistName.isEmpty ? song.artistName : nil }
}
