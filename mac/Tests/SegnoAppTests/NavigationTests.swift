import AppKit
import SegnoClient
import Testing

@testable import SegnoApp

/// ‹ › (REQ-BRW-09): one root, the pages over it, and the pages ‹ left.
@MainActor
struct NavigationTests {
  private let artist = LibraryRoute.artist(ArtistStub(id: "ar_1", name: "Epica"))
  private let album = LibraryRoute.album(AlbumStub(id: "al_1"))
  private let other = AlbumStub(id: "al_2")
  private let navigation = LibraryNavigation()

  @Test func backKeepsThePageForForward() {
    navigation.open(artist)
    navigation.open(album)
    #expect(navigation.back() && navigation.path == [artist])
    #expect(navigation.forward() && navigation.path == [artist, album])
    #expect(!navigation.forward())
    navigation.back()
    navigation.back()
    #expect(navigation.forwardPath == [album, artist] && !navigation.canGoBack && !navigation.back())
    navigation.forward()
    #expect(navigation.path == [artist])
    // Another page is another way.
    navigation.open(.album(other))
    #expect(!navigation.canGoForward)
  }

  /// REQ-BRW-12
  @Test func nothingLeadsToADeletedPlaylist() {
    let gone = LibraryRoute.playlist(PlaylistStub(id: "pl_1"))
    navigation.open(gone)
    navigation.leave(gone)
    #expect(navigation.path.isEmpty && !navigation.canGoForward && navigation.lastStep?.kind == .back)
    // Beneath the page that is shown, which stays.
    navigation.open(gone)
    navigation.open(album)
    let step = navigation.lastStep
    navigation.leave(gone)
    #expect(navigation.path == [album] && navigation.lastStep == step)
    // Behind ›.
    navigation.select(.home)
    navigation.open(gone)
    navigation.open(album)
    navigation.back()
    navigation.back()
    navigation.leave(gone)
    #expect(navigation.path.isEmpty && navigation.forwardPath == [album])
    // One that was not open changes nothing.
    navigation.leave(gone)
    #expect(navigation.forwardPath == [album])
  }

  @Test func whatShowsNothingNewKeepsForward() {
    navigation.select(.artists)
    navigation.open(artist)
    navigation.open(album)
    navigation.back()
    navigation.open(.artist(ArtistStub(id: "ar_1", name: "Known now")))
    #expect(navigation.path == [artist] && navigation.canGoForward)
    navigation.back()
    navigation.select(.artists)
    #expect(navigation.forwardPath == [album, artist])
    // The lit section, from a page over it, is a new place. So is another section.
    navigation.forward()
    navigation.select(.artists)
    #expect(navigation.path.isEmpty && !navigation.canGoForward)
    navigation.open(album)
    navigation.back()
    navigation.select(.albums)
    #expect(navigation.root == .albums && !navigation.canGoForward)
  }

  /// ⌃⌘← and ⌃⌘→
  @Test func anotherAlbumTakesThePlaceOfTheShownOne() {
    navigation.open(artist)
    navigation.switchAlbum(to: other, direction: 1)
    #expect(navigation.path == [artist])
    navigation.open(album)
    navigation.switchAlbum(to: other, direction: 1)
    #expect(navigation.path == [artist, .album(other)])
    #expect(navigation.lastStep?.kind == .album(direction: 1))
    navigation.back()
    #expect(navigation.path == [artist] && navigation.forwardPath == [.album(other)])
  }

  @Test func theShownRootKeepsItsPageAndSearchStartsOver() {
    let home = navigation.rootToken
    navigation.open(album)
    navigation.select(.home)
    #expect(navigation.path.isEmpty && navigation.rootToken == home)
    navigation.select(.search)
    let search = navigation.rootToken
    #expect(search != home)
    navigation.select(.search)
    #expect(navigation.rootToken != search)
    navigation.open(album)
    navigation.startOver()
    #expect(navigation.path.isEmpty && navigation.forwardPath.isEmpty)
  }

  @Test func whatTheStackPopsCountsAsBack() {
    navigation.open(artist)
    navigation.open(album)
    navigation.stackPath = []
    #expect(navigation.path.isEmpty && navigation.forwardPath == [album, artist])
    #expect(navigation.lastStep?.kind == .back)
  }

  @Test func sideButtonsAndSwipes() {
    func step(_ type: NSEvent.EventType, _ button: Int = 0, _ swipe: CGFloat = 0) -> HistoryStep? {
      HistoryStep(type: type, buttonNumber: button, swipeDeltaX: swipe)
    }
    #expect(step(.otherMouseDown, 3) == .back && step(.otherMouseDown, 4) == .forward)
    #expect(step(.otherMouseDown, 2) == nil)
    #expect(step(.swipe, 0, 1) == .back && step(.swipe, 0, -1) == .forward && step(.swipe) == nil)
  }

  /// REQ-BRW-07: ⌘↑ and Show Artist.
  @Test func anAlbumLeadsToItsFirstArtist() {
    let album = Album.sample("al_1") {
      $0.artists = [AlbumArtist(id: "ar_1", name: "Epica"), AlbumArtist(id: "ar_2", name: "Guest")]
    }
    #expect(album.artist?.id == "ar_1" && album.artist?.name == "Epica")
    #expect(Album.sample("al_2").artist == nil)
  }

  /// All of the artist's own albums, section after section as on the artist page. What they only appear on is not theirs.
  @Test func theAlbumsAroundOne() {
    func album(_ id: String, _ section: SegnoClient.Section) -> Album { .sample(id) { $0.section = section } }
    let artist = ArtistPage(
      artist: Artist(
        id: "ar", name: "", sortName: "", letter: "", genres: [], albumCount: 0, releaseCount: 0, songCount: 0,
        cover: nil, accent: nil, meanRating: nil, playCount: 0, lastPlayedAt: nil),
      albums: [
        album("live", .live), album("one", .albums), album("guest", .appearsOn), album("two", .albums),
        album("demo", .demos), album("ep", .eps),
      ])
    func around(_ id: String, grouped: Bool = true) -> [String?] {
      let page = AlbumPage(album: .sample(id), songs: [])
      return [-1, 1].map { page.neighbour($0, in: artist, grouped: grouped)?.id }
    }
    #expect(around("one") == [nil, "two"])
    #expect(around("two") == ["one", "ep"])
    #expect(around("live") == ["ep", "demo"])
    #expect(around("demo") == ["live", nil])
    #expect(around("guest") == [nil, nil])
    // One list by year: all are of the same one here.
    #expect(around("one", grouped: false) == ["live", "two"] && around("guest", grouped: false) == [nil, nil])
    #expect(AlbumPage(album: .sample("one"), songs: []).neighbour(1, in: nil, grouped: true) == nil)
  }
}

/// How a page arrives.
@MainActor
final class ArrivalTests {
  private var now = ContinuousClock.now
  private lazy var navigation = LibraryNavigation(clock: { [unowned self] in now })
  private let artist = LibraryRoute.artist(ArtistStub(id: "ar_1", name: ""))
  private let album = LibraryRoute.album(AlbumStub(id: "al_1"))

  /// The offset of what `step` shows, after a pause.
  private func offset(_ step: () -> Void) -> CGFloat? {
    now += .seconds(1)
    step()
    return navigation.lastStep?.arrival(reduceMotion: false)?.offset
  }

  @Test func aSectionComesFromItsSide() {
    #expect(offset { navigation.select(.albums) } == 24)
    #expect(offset { navigation.select(.artists) } == -24)
    #expect(offset { navigation.select(.search) } == 24)
    #expect(offset { navigation.select(.search) } == 0)
    #expect(offset { navigation.select(.artists) } == -24)
    #expect(offset { navigation.open(artist) } == 24)
    #expect(navigation.lastStep?.destination == artist)
    // The lit section over its root is a step back.
    #expect(offset { navigation.select(.artists) } == -24)
    #expect(navigation.lastStep?.destination == nil)
    #expect(offset { navigation.open(album) } == 24)
    #expect(offset { navigation.switchAlbum(to: AlbumStub(id: "al_0"), direction: -1) } == -24)
  }

  @Test func whatChangesNothingIsNoStep() {
    navigation.select(.albums)
    let step = navigation.lastStep
    navigation.select(.albums)
    navigation.back()
    navigation.forward()
    #expect(navigation.lastStep == step)
  }

  /// It is measured from the step just before.
  @Test func quickStepsDoNotMove() {
    navigation.open(artist)
    #expect(navigation.lastStep?.isInstant == false)
    now += .milliseconds(149)
    navigation.open(album)
    #expect(navigation.lastStep?.arrival(reduceMotion: false) == nil)
    now += .milliseconds(100)
    navigation.back()
    #expect(navigation.lastStep?.isInstant == true)
    now += .milliseconds(150)
    navigation.back()
    #expect(navigation.lastStep?.isInstant == false)
  }

  @Test func reducedMotionOnlyFades() {
    navigation.open(album)
    #expect(navigation.lastStep?.arrival(reduceMotion: false) == PageMotion(offset: 24, seconds: 0.22))
    #expect(navigation.lastStep?.arrival(reduceMotion: true) == PageMotion(offset: 0, seconds: 0.22))
  }
}

/// The toolbar's field and the page column.
@MainActor
struct SearchFieldTests {
  private let navigation = LibraryNavigation()
  private let search = LibrarySearch()

  /// As the window does it.
  private func type(_ query: String) {
    search.query = query
    search.queryChanged(navigation)
    search.rootChanged(navigation)
  }

  @Test func typingShowsSearchAndClearingLeadsBack() {
    navigation.select(.albums)
    type("  ")
    #expect(navigation.root == .albums)
    type("e")
    type("ep")
    #expect(navigation.root == .search && search.query == "ep")
    type("")
    #expect(navigation.root == .albums)
  }

  /// An empty Search is never shown.
  @Test func backFromAResultAfterTheSearchEnded() {
    navigation.select(.artists)
    type("ep")
    navigation.open(.album(AlbumStub(id: "al")))
    type("")
    #expect(navigation.root == .search && navigation.path.count == 1)
    navigation.back()
    search.pathChanged(navigation)
    #expect(navigation.root == .artists)
  }

  @Test func aSectionEndsTheSearch() {
    type("ep")
    navigation.select(.albums)
    search.rootChanged(navigation)
    #expect(search.query.isEmpty)
    search.queryChanged(navigation)
    #expect(navigation.root == .albums)
  }
}
