import SegnoClient

extension AlbumOrder {
  static let all: [AlbumOrder] = [.added, .released, .bestNew, .played, .title]

  /// In the settings.
  var name: String { "\(self)" }

  init(name: String) {
    self = Self.all.first { $0.name == name } ?? .added
  }

  var title: String {
    switch self {
    case .added: "Recently Added"
    case .released: "Recent Releases"
    case .bestNew: "Best New"
    case .played: "Recently Played"
    case .title: "Title"
    }
  }
}

/// Albums that follow each other under the same heading of the core's.
struct AlbumGroup: Equatable, Identifiable {
  /// The heading, and how often it came before: an album out of its order brings one back. A group keeps its id when
  /// another is new above it.
  let id: String
  let title: String
  let isLetter: Bool
  private(set) var albums: [Album]

  /// Off the main actor: it may be thousands of albums.
  @concurrent
  nonisolated static func read(_ core: any SegnoCoreProtocol, _ order: AlbumOrder) async throws -> [AlbumGroup] {
    of(try await core.albums(order: order, zone: LocalZone()))
  }

  /// The beginning of `read`'s list (REQ-BRW-10).
  @concurrent
  nonisolated static func start(
    _ core: any SegnoCoreProtocol, _ order: AlbumOrder
  ) async throws -> ListStart<[AlbumGroup]> {
    let start = try await core.albumsStart(order: order, zone: LocalZone())
    return ListStart(of(start.albums), rows: start.albums.count, total: start.total)
  }

  nonisolated static func of(_ sorted: [SortedAlbum]) -> [AlbumGroup] {
    var groups: [AlbumGroup] = []
    var times: [Heading: Int] = [:]
    var last: Heading?
    for one in sorted {
      if one.heading != last {
        last = one.heading
        let title = Words.of(one.heading)
        let isLetter = if case .letter = one.heading { true } else { false }
        groups.append(
          AlbumGroup(id: "\(title) \(times[one.heading, default: 0])", title: title, isLetter: isLetter, albums: []))
        times[one.heading, default: 0] += 1
      }
      groups[groups.count - 1].albums.append(one.album)
    }
    return groups
  }
}
