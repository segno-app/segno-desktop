import Foundation
import SegnoClient

/// Home's layout, once per width step (REQ-BRW-02). A cover is a whole number of points and never cut.
/// What that leaves over goes into the gaps, less than 2.5 a gap, so that every row ends at the right edge.
///
/// - The top: the large cover of the album played last, 32, then Recently Played, a wall of two rows. The large cover
///   is `2 × tile + 48`, so its foot lines up with that of the wall's second row.
/// - The wall fills its width: 12 between tiles, the most columns whose tile is at least 76. From 10 columns on the
///   columns stay at 10 and tiles and large cover grow together up to a tile of 104; past that, the fewest columns
///   whose tile is at most 104.
/// - New in Library: 20 between covers, each at most 160.
/// - Best New: two rows at most 104, 16 between columns, 12 between rows, at least four columns.
/// - Playlists: two columns of three rows, 36 apart; one column of four in a content narrower than 660.
struct HomeLayout: Equatable {
  static let wallGap: CGFloat = 12
  static let wallTile: CGFloat = 76
  static let wallTileMax: CGFloat = 104
  static let wallColumnsBeforeGrowth = 10
  /// The large cover over two tiles: the wall's heading and the gap between its two rows.
  static let heroOverTiles: CGFloat = 48
  static let heroToWall: CGFloat = 32
  static let shelfGap: CGFloat = 20
  static let shelfCoverMax: CGFloat = 160
  static let wallRows = 2
  static let bestRows = 2
  static let bestCoverMax: CGFloat = 104
  static let bestColumnGap: CGFloat = 16
  static let bestRowGap: CGFloat = 12
  static let bestColumnsMin = 4
  static let playlistTwoColumnsFrom: CGFloat = 660
  static let playlistColumnGap: CGFloat = 36

  let margin: CGFloat
  let contentWidth: CGFloat
  let heroSize: CGFloat
  let wallTile: CGFloat
  let wallColumns: Int
  /// Between the covers of a row, here and below.
  let wallSpacing: CGFloat
  let shelfCover: CGFloat
  let shelfColumns: Int
  let shelfSpacing: CGFloat
  let bestCover: CGFloat
  let bestColumns: Int
  let bestSpacing: CGFloat
  let playlistColumns: Int
  let playlistRows: Int
  let playlistColumnWidth: CGFloat

  var wallPage: Int { wallColumns * Self.wallRows }
  var bestPage: Int { bestColumns * Self.bestRows }
  var playlistPage: Int { playlistColumns * playlistRows }
  var wallWidth: CGFloat { contentWidth - heroSize - Self.heroToWall }

  init(width: CGFloat) {
    margin = PageMetrics.margin(width: width)
    contentWidth = max(width - 2 * margin, 200)
    (wallTile, wallColumns) = Self.wall(contentWidth)
    heroSize = (2 * wallTile + Self.heroOverTiles).rounded(.down)
    (shelfColumns, shelfCover) = Self.shelf(contentWidth)
    (bestColumns, bestCover) = Self.best(contentWidth)
    wallSpacing = Self.spacing(
      contentWidth - heroSize - Self.heroToWall, columns: wallColumns, cover: wallTile, least: Self.wallGap)
    shelfSpacing = Self.spacing(contentWidth, columns: shelfColumns, cover: shelfCover, least: Self.shelfGap)
    bestSpacing = Self.spacing(contentWidth, columns: bestColumns, cover: bestCover, least: Self.bestColumnGap)
    let two = contentWidth >= Self.playlistTwoColumnsFrom
    playlistColumns = two ? 2 : 1
    playlistRows = two ? 3 : 4
    playlistColumnWidth = two ? ((contentWidth - Self.playlistColumnGap) / 2).rounded(.down) : contentWidth
  }

  /// The gap with which the covers end at the row's right edge.
  private static func spacing(_ width: CGFloat, columns: Int, cover: CGFloat, least: CGFloat) -> CGFloat {
    columns > 1 ? max(least, (width - CGFloat(columns) * cover) / CGFloat(columns - 1)) : least
  }

  /// The top takes `hero + 32 + n × tile + (n − 1) × 12` with `hero = 2 × tile + 48`, so for n columns that fill it the
  /// tile is `(content − 68 − 12 n) / (n + 2)`.
  static func wall(_ content: CGFloat) -> (tile: CGFloat, columns: Int) {
    let free = content - heroOverTiles - heroToWall + wallGap
    func filling(_ columns: Int) -> CGFloat {
      ((free - wallGap * CGFloat(columns)) / CGFloat(columns + 2)).rounded(.down)
    }
    // The most columns whose tile is at least 76.
    let atBase = max(1, Int((free - 2 * wallTile) / (wallTile + wallGap)))
    if atBase < wallColumnsBeforeGrowth { return (max(wallTile, filling(atBase)), atBase) }
    let grown = filling(wallColumnsBeforeGrowth)
    if grown <= wallTileMax { return (grown, wallColumnsBeforeGrowth) }
    // The fewest columns whose tile is at most 104.
    let atMax = Int(((free - 2 * wallTileMax) / (wallTileMax + wallGap)).rounded(.up))
    return (filling(atMax), atMax)
  }

  /// The fewest columns whose cover is at most 160, the covers filling the row.
  static func shelf(_ content: CGFloat) -> (columns: Int, cover: CGFloat) {
    let columns = max(1, Int(((content + shelfGap) / (shelfCoverMax + shelfGap)).rounded(.up)))
    return (columns, ((content - shelfGap * CGFloat(columns - 1)) / CGFloat(columns)).rounded(.down))
  }

  /// The fewest columns, at least four, whose cover is at most 104.
  static func best(_ content: CGFloat) -> (columns: Int, cover: CGFloat) {
    let fewest = Int(((content + bestColumnGap) / (bestCoverMax + bestColumnGap)).rounded(.up))
    let columns = max(bestColumnsMin, fewest)
    return (columns, ((content - bestColumnGap * CGFloat(columns - 1)) / CGFloat(columns)).rounded(.down))
  }

  /// Columns of rows side by side, up to three, 24 apart.
  static func rowColumns(_ content: CGFloat) -> Int {
    max(1, min(3, Int((content + 24) / (250 + 24))))
  }

  /// As many whole items as fit with at least `minGap` between them, the gaps taking the rest.
  static func fit(_ width: CGFloat, item: CGFloat, minGap: CGFloat) -> (columns: Int, gap: CGFloat) {
    let columns = max(1, Int((width + minGap) / (item + minGap)))
    let gap = columns > 1 ? (width - CGFloat(columns) * item) / CGFloat(columns - 1) : 0
    return (columns, max(gap, 0))
  }
}

/// Which items a shelf shows on a page of it. A page past the end is the last one.
struct Paging: Equatable {
  let shown: Int
  let pages: Int
  let range: Range<Int>

  init(page: Int, size: Int, count: Int) {
    let size = max(size, 1)
    pages = max(1, (count + size - 1) / size)
    shown = min(page, pages - 1)
    range = min(shown * size, count)..<min(count, (shown + 1) * size)
  }
}

/// What Home shows of Recently Played: the large cover and the wall.
struct HomePlayed: Equatable {
  let hero: Album?
  let wall: [Album]

  /// In Segno's order, without the album in the player, so no cover stands twice in the window.
  init(_ albums: [Album], isInPlayer: (Album) -> Bool) {
    let others = albums.filter { !isInPlayer($0) }
    hero = others.first
    wall = Array(others.dropFirst())
  }
}

enum HomeFacts {
  static let recentCount: UInt32 = 40
  static let newCount: UInt32 = 24
  static let bestCount: UInt32 = 32

  /// In the heading row under the pointer: "Sunset Mission · yesterday · 3/10", the song only where the album is
  /// unfinished.
  static func readout(_ album: Album, now: Date, calendar: Calendar = .current) -> String {
    line(
      album.name, album.lastStartedAt.map { AlbumFacts.relative(Date(ms: $0), now: now, calendar: calendar) },
      album.resume.map { "\($0.index + 1)/\(album.songCount)" })
  }

  /// "Parasomnia · Dream Theater · 2025".
  static func bestReadout(_ album: Album) -> String {
    line(album.name, album.artistName, AlbumFacts.year(of: album).map(String.init))
  }

  /// Four tiles of a playlist without a picture, from one to four covers: fewer repeat in order.
  static func mosaic<Tile>(_ covers: [Tile]) -> [Tile] {
    covers.isEmpty ? [] : (0..<4).map { covers[$0 % covers.count] }
  }
}
