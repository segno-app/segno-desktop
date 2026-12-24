import Foundation
import Observation
import SegnoClient
import SwiftUI

/// The page column's roots: the toolbar's three sections, and Search.
enum LibrarySection: Identifiable {
  case home, artists, albums, search

  /// The toolbar's switch, in its order, which is also that of ⌘1 to 3.
  static let switchable: [LibrarySection] = [.home, .artists, .albums]

  var id: Self { self }

  /// A section further right in the toolbar arrives from the right.
  var order: Int {
    switch self {
    case .home: 0
    case .artists: 1
    case .albums: 2
    case .search: 3
    }
  }

  var title: String {
    switch self {
    case .home: "Home"
    case .artists: "Artists"
    case .albums: "Albums"
    case .search: "Search"
    }
  }

  var systemImage: String {
    switch self {
    case .home: "house"
    case .artists: "person.2"
    case .albums: "square.stack"
    case .search: "magnifyingglass"
    }
  }
}

/// What the place an album was opened from knows of it, so that its page has the header at once. Two of the same album are
/// the same page.
struct AlbumStub: Hashable {
  let id: String
  var name = ""
  var artistName = ""
  var year: Int32?
  var songCount: UInt32?
  /// Nil when nothing is known of its colour yet.
  var colour: Showing?
  var cover: Cover?

  init(id: String) {
    self.id = id
  }

  init(_ album: Album) {
    id = album.id
    name = album.name
    artistName = album.artistName
    year = AlbumFacts.year(of: album)
    songCount = album.songCount
    colour = .own(cover: album.cover, palette: album.accent)
    cover = album.cover
  }

  static func == (one: Self, other: Self) -> Bool { one.id == other.id }

  func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

struct ArtistStub: Hashable {
  let id: String
  let name: String
  var cover: Cover?
  /// Nil when nothing is known of its colour yet.
  var colour: Showing?

  static func == (one: Self, other: Self) -> Bool { one.id == other.id }

  func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

extension ArtistStub {
  init(_ artist: Artist) {
    self.init(
      id: artist.id, name: artist.name, cover: artist.cover,
      colour: .own(cover: artist.cover, palette: artist.accent))
  }
}

struct PlaylistStub: Hashable {
  let id: String
  var name = ""
  var songCount: UInt32?
  var cover: Cover?
  var mosaic: [Cover] = []
  /// Nil when nothing is known of its colour yet.
  var colour: Showing?

  init(id: String) {
    self.id = id
  }

  init(_ playlist: Playlist) {
    id = playlist.id
    name = playlist.name
    songCount = playlist.songCount
    cover = playlist.cover
    mosaic = playlist.mosaic
    colour = .own(cover: playlist.cover, palette: playlist.accent)
  }

  static func == (one: Self, other: Self) -> Bool { one.id == other.id }

  func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

/// A page over a root.
enum LibraryRoute: Hashable {
  case album(AlbumStub)
  case artist(ArtistStub)
  case playlist(PlaylistStub)
  /// Show All of one kind of search results.
  case searchAll(SearchScope)
}

/// The last step of the page column, for the page it shows to arrive.
struct PageStep: Equatable {
  enum Kind: Equatable {
    case push, back, forward
    /// Another root, from the right (1) or the left (-1); 0 when the same one starts over.
    case section(direction: Int)
    /// The artist's next (1) or previous (-1) album in the place of this one.
    case album(direction: Int)
  }

  let kind: Kind
  let id: Int
  let time: ContinuousClock.Instant
  /// Nil for the root.
  let destination: LibraryRoute?
  /// So soon after the step before (key repeat) that the page is simply there.
  let isInstant: Bool

  /// How the page arrives. Reduced motion keeps the fade and drops the way.
  func arrival(reduceMotion: Bool) -> PageMotion? {
    guard !isInstant else { return nil }
    let (arrival, direction): (Arrival, Int) =
      switch kind {
      case .push, .forward: (.page, 1)
      case .back: (.page, -1)
      case .section(0): (.fade, 0)
      case .section(let direction), .album(let direction): (.page, direction)
      }
    return PageMotion(offset: reduceMotion ? 0 : CGFloat(direction) * arrival.travel, seconds: arrival.seconds)
  }
}

/// From where an arriving page comes, and how long that takes.
struct PageMotion: Equatable {
  let offset: CGFloat
  let seconds: TimeInterval
}

/// Where the page column is, and the way back and forward: one root and the pages over it.
///
/// ‹ keeps the page it leaves for ›. Another page or root clears that; the root that is already shown keeps it, so a slip
/// on the switch loses nothing. A new sign-in starts over.
@MainActor @Observable
final class LibraryNavigation {
  static let instantSteps: Duration = .milliseconds(150)

  private(set) var root = LibrarySection.home
  private(set) var path: [LibraryRoute] = []
  /// The next one last.
  private(set) var forwardPath: [LibraryRoute] = []
  /// Changes when the root's page starts over.
  private(set) var rootToken = UUID()
  private(set) var lastStep: PageStep?
  /// The user is asked whether to delete `playlistToDelete`, which stays while the question closes.
  var asksToDelete = false
  private(set) var playlistToDelete: Playlist?

  @ObservationIgnored private let clock: () -> ContinuousClock.Instant
  /// Over the pages. Every step leads out of it, and ‹ does nothing else.
  @ObservationIgnored private let nowPlaying: NowPlaying?

  init(nowPlaying: NowPlaying? = nil, clock: @escaping () -> ContinuousClock.Instant = { .now }) {
    self.nowPlaying = nowPlaying
    self.clock = clock
  }

  func startOver() {
    (path, forwardPath, rootToken) = ([], [], UUID())
    asksToDelete = false
  }

  func askToDelete(_ playlist: Playlist) { (playlistToDelete, asksToDelete) = (playlist, true) }

  /// `completing`: the switch belongs to the step before, as when ‹ leaves the last page over a search that has ended, so
  /// both arrive as one.
  func select(_ section: LibrarySection, completing: Bool = false) {
    let kind: PageStep.Kind =
      section != root
      ? .section(direction: section.order > root.order ? 1 : -1) : path.isEmpty ? .section(direction: 0) : .back
    step(kind, completing: completing) {
      if section != root || !path.isEmpty { forwardPath = [] }
      if section != root || section == .search { rootToken = UUID() }
      (root, path) = (section, [])
    }
  }

  func open(_ route: LibraryRoute) {
    guard path.last != route else { return uncover() }
    step(.push) {
      forwardPath = []
      path.append(route)
    }
  }

  /// In the place of the album that is shown, so ‹ still leads to where that was opened from.
  func switchAlbum(to stub: AlbumStub, direction: Int) {
    guard case .album(let shown) = path.last, shown != stub else { return }
    step(.album(direction: direction)) {
      forwardPath = []
      path[path.count - 1] = .album(stub)
    }
  }

  /// To the page beneath Now Playing.
  func uncover() { nowPlaying?.closeAfterStep() }

  private var isCovered: Bool { nowPlaying?.isShown == true }

  var canGoBack: Bool { isCovered || !path.isEmpty }

  @discardableResult
  func back() -> Bool {
    if isCovered {
      nowPlaying?.close()
      return true
    }
    guard let top = path.last else { return false }
    step(.back) {
      forwardPath.append(top)
      path.removeLast()
    }
    return true
  }

  /// It is gone for good: ‹ and › do not lead there, and if it is shown, the page before it is.
  func leave(_ gone: LibraryRoute) {
    forwardPath.removeAll { $0 == gone }
    guard path.contains(gone) else { return }
    let isShown = path.last == gone
    step(isShown ? .back : nil, uncovers: false) { path.removeAll { $0 == gone } }
  }

  var canGoForward: Bool { !forwardPath.isEmpty }

  @discardableResult
  func forward() -> Bool {
    guard let next = forwardPath.last else { return false }
    step(.forward) {
      forwardPath.removeLast()
      path.append(next)
    }
    return true
  }

  /// For the `NavigationStack`, which only ever shortens the path by itself. That counts as ‹.
  var stackPath: [LibraryRoute] {
    get { path }
    set {
      guard newValue.count < path.count else { return }
      forwardPath.append(contentsOf: path[newValue.count...].reversed())
      path = newValue
      note(.back)
    }
  }

  /// Without the stack's own animation: the page arrives by itself (`PageArrival`).
  /// Nil: nothing arrives, because the page that is shown stays.
  private func step(
    _ kind: PageStep.Kind?, completing: Bool = false, uncovers: Bool = true, _ change: () -> Void
  ) {
    let before = (path, rootToken)
    var transaction = Transaction()
    transaction.disablesAnimations = true
    withTransaction(transaction, change)
    if let kind, path != before.0 || rootToken != before.1 { note(kind, completing: completing) }
    if uncovers { uncover() }
  }

  private func note(_ kind: PageStep.Kind, completing: Bool = false) {
    let now = clock()
    let isInstant =
      lastStep.map { completing ? $0.isInstant : $0.time.duration(to: now) < Self.instantSteps } ?? false
    // Beneath Now Playing the page is there before the fade.
    lastStep = PageStep(
      kind: kind, id: (lastStep?.id ?? 0) + 1, time: now, destination: path.last, isInstant: isInstant || isCovered)
  }
}

/// The toolbar's search field.
@MainActor @Observable
final class LibrarySearch {
  var query = ""
  /// Grows with ⌘F.
  private(set) var focusRequests = 0
  /// The keyboard is in the field.
  var fieldIsFocused = false
  /// Grows with Return in the field.
  private(set) var submits = 0
  @ObservationIgnored private var sectionBefore = LibrarySection.home

  func requestFocus() { focusRequests += 1 }
  func submit() { submits += 1 }

  /// Spaces alone are none.
  private var isSearch: Bool { !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

  /// Typing shows Search, also from a page opened out of it. Clearing the field goes back to the section it started from.
  func queryChanged(_ navigation: LibraryNavigation) {
    guard isSearch else { return ended(navigation) }
    guard navigation.root != .search || !navigation.path.isEmpty else { return navigation.uncover() }
    if navigation.root != .search { sectionBefore = navigation.root }
    navigation.select(.search)
  }

  /// An empty Search is never shown: from a page over it, ‹ leads on to that section.
  func pathChanged(_ navigation: LibraryNavigation) {
    ended(navigation, completing: true)
  }

  private func ended(_ navigation: LibraryNavigation, completing: Bool = false) {
    let onlyShowsAll = navigation.path.allSatisfy { if case .searchAll = $0 { true } else { false } }
    guard !isSearch, navigation.root == .search, onlyShowsAll else { return }
    navigation.select(sectionBefore, completing: completing)
  }

  /// A section by the switch or its key ends the search.
  func rootChanged(_ navigation: LibraryNavigation) {
    if navigation.root != .search { query = "" }
  }

  func startOver() { query = "" }
}

extension Song {
  /// Whom Show Artist leads to.
  var artist: ArtistStub? {
    credit.lazy.compactMap { piece in piece.artistId.map { ArtistStub(id: $0, name: piece.text) } }.first
  }

  /// Where Show Album leads to.
  var album: AlbumStub? {
    guard let albumId else { return nil }
    var stub = AlbumStub(id: albumId)
    (stub.name, stub.artistName, stub.cover) = (albumName, albumArtistName, cover)
    return stub
  }
}
