import Foundation
import SegnoClient

/// Which results the page shows: all three kinds, or every match of one (Show All).
enum SearchScope: Hashable, Sendable {
  case all, artists, albums, songs

  var kind: FoundKind {
    switch self {
    case .all, .artists: .artists
    case .albums: .albums
    case .songs: .songs
    }
  }
}

struct SearchKey: Hashable, Sendable {
  let query: String
  let scope: SearchScope
}

/// Search's words.
enum SearchFacts {
  /// The most Segno gives at once.
  static let step: UInt32 = 100

  /// What Return opens, which the core says and the page marks. Nothing plays.
  static func topResult(_ found: Found) -> LibraryRoute? {
    switch found.best {
    case .artists: found.artists.first.map { .artist(ArtistStub($0)) }
    case .albums: found.albums.first.map { .album(AlbumStub($0)) }
    case .songs: found.songs.first?.album.map { .album($0) }
    case nil: nil
    }
  }

  /// Show All's next matches added to those shown, none twice, with Segno's latest total. An answer with nothing new
  /// ends the list, so a library that shrank is not asked for the same again and again.
  static func appending(_ page: Found, to found: Found, scope: SearchScope) -> Found {
    let artists = Set(found.artists.map(\.id))
    let albums = Set(found.albums.map(\.id))
    let songs = Set(found.songs.map(\.id))
    var all = found
    all.artists += page.artists.filter { !artists.contains($0.id) }
    all.albums += page.albums.filter { !albums.contains($0.id) }
    all.songs += page.songs.filter { !songs.contains($0.id) }
    switch scope {
    case .artists:
      all.artistsTotal = all.artists.count > found.artists.count ? page.artistsTotal : UInt32(all.artists.count)
    case .albums: all.albumsTotal = all.albums.count > found.albums.count ? page.albumsTotal : UInt32(all.albums.count)
    case .songs: all.songsTotal = all.songs.count > found.songs.count ? page.songsTotal : UInt32(all.songs.count)
    case .all: break
    }
    return all
  }

  /// How many of a scope's kind are there, and how many Segno has.
  static func count(_ found: Found, scope: SearchScope) -> (have: Int, total: Int) {
    switch scope.kind {
    case .artists: (found.artists.count, Int(found.artistsTotal))
    case .albums: (found.albums.count, Int(found.albumsTotal))
    case .songs: (found.songs.count, Int(found.songsTotal))
    }
  }

  /// `found` with Segno's next matches after those it has.
  static func more(
    _ core: any SegnoCoreProtocol, to found: Found, query: String, scope: SearchScope
  ) async throws -> Found {
    let offset = UInt32(count(found, scope: scope).have)
    let page = try await core.searchMore(text: query, kind: scope.kind, offset: offset, count: step)
    return appending(page, to: found, scope: scope)
  }

  /// Show All's list, at least as long as `atLeast` as far as Segno has that many.
  static func list(
    _ core: any SegnoCoreProtocol, query: String, scope: SearchScope, atLeast: Int
  ) async throws -> Found {
    var found = try await core.searchMore(text: query, kind: scope.kind, offset: 0, count: step)
    while case (let have, let total) = count(found, scope: scope), have < min(atLeast, total) {
      found = try await more(core, to: found, query: query, scope: scope)
    }
    return found
  }
}

/// Search's layout, once per width step.
struct SearchLayout: Equatable {
  static let picture: CGFloat = 52
  /// Of artists and of albums.
  static let rows = 2

  let margin: CGFloat
  /// Tiles side by side, up to three, 24 apart.
  let columns: Int

  init(width: CGFloat) {
    margin = PageMetrics.margin(width: width)
    columns = HomeLayout.rowColumns(max(width - 2 * margin, 200))
  }
}
