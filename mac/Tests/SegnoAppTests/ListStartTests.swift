import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// Long lists show their beginning first (REQ-BRW-10; architecture §7).
@Suite("The beginning of a long list", .serialized)
@MainActor
struct ListStartTests {
  private let asked = Notes()
  private let waits = TestWaits()
  private let core: FakeCore
  private let music: Music
  private let navigation = LibraryNavigation()
  private let search = LibrarySearch()
  private let settings: UserDefaults
  /// What Segno says.
  private let hear: (Update) -> Void

  init() throws {
    let core = FakeCore(asked.note)
    var heard: (any Listener)?
    music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      wait: waits.wait,
      start: { listener in
        heard = listener
        return core
      }, signedOut: { _ in })
    let listener = try #require(heard)
    hear = { listener.update(update: $0) }
    self.core = core
    let suite = "ListStartTests.\(UUID().uuidString)"
    settings = try #require(UserDefaults(suiteName: suite))
    settings.set(AlbumOrder.title.name, forKey: AlbumsPage.orderKey)
    core.library.withLock {
      $0.albums = (0..<400).map {
        SortedAlbum(album: .sample("al\($0)"), heading: .letter(letter: $0 < 200 ? "A" : "B"))
      }
      $0.artists = (0..<400).map {
        Artist.sample($0 < 300 ? "artist \($0)" : "zed \($0)", letter: $0 < 300 ? "A" : "Z")
      }
    }
  }

  private func count(_ what: String) -> Int { asked.all.filter { $0 == what }.count }

  private func shown(_ order: AlbumOrder = .title) -> Int? {
    music.pages[albums: order].value?.reduce(0) { $0 + $1.albums.count }
  }

  private func page(_ view: some View, isInFront: Bool = true) -> some View {
    view.environment(\.isInFront, isInFront).environment(music).environment(music.theme).environment(navigation)
      .environment(search).defaultAppStorage(settings)
  }

  /// As if it were in front, which no window of a test may be: it takes the keys given to it.
  private final class KeyWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    /// Else macOS beeps for a key that no view takes, on the Mac that the tests run on.
    override func noResponder(for eventSelector: Selector) {}
  }

  private func window(_ view: some View, isInFront: Bool = true) -> (NSWindow, NSView) {
    let host = NSHostingView(rootView: AnyView(page(view, isInFront: isInFront)))
    let window = KeyWindow(
      contentRect: CGRect(x: 0, y: 0, width: 1_000, height: 700), styleMask: [], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    return (window, host)
  }

  private func find<Found: NSView>(_ kind: Found.Type, in view: NSView) -> Found? {
    view as? Found ?? view.subviews.lazy.compactMap { find(kind, in: $0) }.first
  }

  private func offset(_ host: NSView) -> CGFloat {
    host.layoutSubtreeIfNeeded()
    return find(NSScrollView.self, in: host)?.contentView.bounds.minY ?? -1
  }

  /// Where the list comes to rest: a lazy grid corrects its place for a moment after a scroll.
  private func rest(_ host: NSView) async throws -> CGFloat {
    var last = offset(host)
    var times = 0
    try await until {
      let now = offset(host)
      times = now == last ? times + 1 : 0
      last = now
      return times > 15
    }
    return last
  }

  private func scroll(_ host: NSView, to y: CGFloat) throws {
    let list = try #require(find(NSScrollView.self, in: host))
    list.contentView.scroll(to: NSPoint(x: 0, y: y))
    list.reflectScrolledClipView(list.contentView)
  }

  private func height(_ host: NSView) -> CGFloat {
    host.layoutSubtreeIfNeeded()
    return find(NSScrollView.self, in: host)?.documentView?.frame.height ?? 0
  }

  /// Waits for a state, however slow the machine is.
  private func until(_ holds: () -> Bool, at place: SourceLocation = #_sourceLocation) async throws {
    let end = ContinuousClock.now + .seconds(30)
    while !holds(), ContinuousClock.now < end { try await Task.sleep(for: .milliseconds(20)) }
    try #require(holds(), sourceLocation: place)
  }

  /// For what must not happen: a moment in which it could.
  private func settle() async throws { try await Task.sleep(for: .milliseconds(150)) }

  @Test("the start is shown with the count of all, then the whole list takes its place and the page stays put")
  func startThenWhole() async throws {
    core.library.withLock { $0.holdsWhole = true }
    let (window, host) = window(AlbumsPage())
    defer { window.close() }
    try await until { shown() == 120 && count("albums title") == 1 }
    let read = music.pages[albums: .title]
    #expect(read.isStart && read.total == 400)
    let ids = read.value?.flatMap(\.albums).map(\.id)
    let group = read.value?.first?.id
    try await until { height(host) > 2_000 }
    try scroll(host, to: 900)
    let before = try await rest(host)
    #expect(before > 500)
    let short = height(host)

    core.library.withLock { $0.holdsWhole = false }
    try await until { shown() == 400 && height(host) > short }
    try await settle()
    let whole = music.pages[albums: .title]
    #expect(!whole.isStart)
    #expect(whole.value?.first?.id == group)
    #expect(whole.value?.flatMap(\.albums).prefix(120).map(\.id) == ids)
    #expect(offset(host) == before)

    // With the list there, no start is asked for again.
    music.refresh()
    try await until { count("albums title") == 2 }
    #expect(count("albums start title") == 1)
  }

  @Test("the header counts all there will be, not the rows of the beginning")
  func headerCount() {
    #expect(Read(value: [0], isStart: true, total: 400).count(shown: 1) == 400)
    #expect(Read(value: [0], isStart: true).count(shown: 1) == nil)
    #expect(Read(value: [0]).count(shown: 1) == 1)
  }

  /// The top of a page as it is drawn, without a scroll bar.
  private func header(_ host: NSView, height: CGFloat) throws -> Data {
    host.layoutSubtreeIfNeeded()
    let area = CGRect(x: 0, y: host.isFlipped ? 0 : host.bounds.height - height, width: 960, height: height)
    let bitmap = try #require(host.bitmapImageRepForCachingDisplay(in: area))
    host.cacheDisplay(in: area, to: bitmap)
    return try #require(bitmap.tiffRepresentation)
  }

  /// The header of a page that does not read, with what is put into its memory.
  private func header(of view: some View, height: CGFloat, filter: String = "", _ put: () -> Void) async throws -> Data
  {
    put()
    let (window, host) = window(view, isInFront: false)
    defer { window.close() }
    if !filter.isEmpty {
      try await until { find(NSSearchField.self, in: host) != nil }
      let field = try #require(find(NSSearchField.self, in: host))
      field.stringValue = filter
      field.sendAction(field.action, to: field.target)
    }
    // Until it is drawn the same twice.
    var last = Data()
    try await until {
      let now = (try? header(host, height: height)) ?? Data()
      defer { last = now }
      return now == last
    }
    try await settle()
    return try header(host, height: height)
  }

  @Test("the Albums header counts all there will be, not the rows of the beginning")
  func albumsHeader() async throws {
    let all = core.library.withLock { $0.albums }
    func drawn(_ rows: Int, isStart: Bool, total: Int?) async throws -> Data {
      try await header(of: AlbumsPage(), height: 30) {
        music.pages[albums: .title] = Read(
          value: AlbumGroup.of(Array(all.prefix(rows))), isStart: isStart, total: total)
      }
    }
    let whole = try await drawn(400, isStart: false, total: nil)
    #expect(try await drawn(120, isStart: true, total: 400) == whole)
    // The picture does show the count.
    #expect(try await drawn(120, isStart: false, total: nil) != whole)
  }

  /// The row of All Artists, under Recently Played.
  private func artistsHeader(_ rows: Int, isStart: Bool, total: Int?, filter: String = "") async throws -> Data {
    let all = core.library.withLock { $0.artists }
    return try await header(of: ArtistsPage(), height: 90, filter: filter) {
      music.pages.allArtists = Read(value: Array(all.prefix(rows)), isStart: isStart, total: total)
    }
  }

  @Test("the Artists header counts all there will be, not the rows of the beginning")
  func artistsCount() async throws {
    let whole = try await artistsHeader(400, isStart: false, total: nil)
    #expect(try await artistsHeader(120, isStart: true, total: 400) == whole)
    #expect(try await artistsHeader(120, isStart: false, total: nil) != whole)
  }

  @Test("while only the beginning is there, a filter shows its matches and no count")
  func filterHasNoCount() async throws {
    let none = try await artistsHeader(120, isStart: true, total: nil, filter: "artist 1")
    #expect(try await artistsHeader(120, isStart: true, total: 400, filter: "artist 1") == none)
    #expect(try await artistsHeader(400, isStart: false, total: nil, filter: "artist 1") != none)
  }

  @Test("Recently Played has no total")
  func playedHasNoTotal() async throws {
    core.library.withLock { $0.holdsWhole = true }
    settings.set(AlbumOrder.played.name, forKey: AlbumsPage.orderKey)
    let (window, _) = window(AlbumsPage())
    defer { window.close() }
    try await until { shown(.played) == 120 }
    #expect(music.pages[albums: .played].isStart && music.pages[albums: .played].total == nil)
  }

  @Test("another order drops both reads of the old one and begins at the top")
  func anotherOrder() async throws {
    core.library.withLock { $0.holdsStart = true }
    let (window, host) = window(AlbumsPage())
    defer { window.close() }
    try await until { count("albums start title") == 1 }
    settings.set(AlbumOrder.added.name, forKey: AlbumsPage.orderKey)
    try await until { count("albums start added") == 1 }
    core.library.withLock { $0.holdsStart = false }
    try await until { shown(.added) == 400 }
    try await settle()
    // The old order's start came too late, and its whole list was not asked for.
    #expect(shown() == nil && count("albums title") == 0)

    try await until { height(host) > 2_000 }
    try scroll(host, to: 900)
    #expect(try await rest(host) > 500)
    settings.set(AlbumOrder.released.name, forKey: AlbumsPage.orderKey)
    try await until { shown(.released) == 400 && offset(host) <= 0 }

    // Also an order whose list is still known, which shows no spinner in between.
    try await until { height(host) > 2_000 }
    try scroll(host, to: 900)
    #expect(try await rest(host) > 500)
    settings.set(AlbumOrder.added.name, forKey: AlbumsPage.orderKey)
    try await until { offset(host) <= 0 }
  }

  @Test("news during a read leave it alone, and one more read follows it")
  func newsDuringARead() async throws {
    core.library.withLock { $0.holdsWhole = true }
    let (window, _) = window(AlbumsPage())
    defer { window.close() }
    try await until { count("albums title") == 1 }
    for news in 1...2 {
      hear(.readPageAgain)
      try await until { music.changes == news }
      try await settle()
    }
    #expect(count("albums title") == 1 && waits.all.isEmpty)
    core.library.withLock { $0.holdsWhole = false }
    // One more, after the wait for further news.
    let pause = Duration.milliseconds(1_500)
    try await until { waits.all == [pause] }
    #expect(shown() == 400 && count("albums title") == 1)
    waits.pass(pause)
    try await until { music.pages[albums: .title].change == music.changes }
    try await settle()
    #expect(count("albums title") == 2 && count("albums start title") == 1 && waits.all.isEmpty)
  }

  @Test("when the rest fails the start stays, and it is asked for again after 5 s, one at a time")
  func restFails() async throws {
    core.library.withLock { $0.wholeError = .NoAnswer }
    let (window, _) = window(AlbumsPage())
    defer { window.close() }
    try await until { waits.all == [restAgain] }
    #expect(shown() == 120 && music.pages[albums: .title].failure == nil && count("albums title") == 1)
    waits.pass(restAgain)
    try await until { count("albums title") == 2 && waits.all == [restAgain] }
    // Try Again does not wait, and leaves one retry, not two.
    music.refresh()
    try await until { count("albums title") == 3 && waits.all == [restAgain] }
    try await settle()
    #expect(waits.all == [restAgain] && count("albums title") == 3)
    core.library.withLock { $0.wholeError = nil }
    waits.pass(restAgain)
    try await until { shown() == 400 }
    try await settle()
    #expect(waits.all.isEmpty && count("albums start title") == 1)
  }

  @Test("leaving ends the retries, and coming back asks for the rest at once")
  func leaveAndReturn() async throws {
    core.library.withLock { $0.wholeError = .NoAnswer }
    let (window, host) = window(AlbumsPage())
    defer { window.close() }
    let view = try #require(host as? NSHostingView<AnyView>)
    try await until { waits.all == [restAgain] }
    view.rootView = AnyView(page(AlbumsPage(), isInFront: false))
    try await until { waits.all.isEmpty }
    try await settle()
    #expect(count("albums title") == 1)
    core.library.withLock { $0.wholeError = nil }
    view.rootView = AnyView(page(AlbumsPage()))
    try await until { shown() == 400 }
    #expect(count("albums title") == 2 && count("albums start title") == 1 && waits.all.isEmpty)
  }

  @Test("after another order's read was dropped, news are still followed")
  func newsAfterAnotherOrder() async throws {
    let (window, _) = window(AlbumsPage())
    defer { window.close() }
    try await until { shown() == 400 }
    core.library.withLock { $0.holdsWhole = true }
    settings.set(AlbumOrder.added.name, forKey: AlbumsPage.orderKey)
    try await until { count("albums added") == 1 }
    settings.set(AlbumOrder.title.name, forKey: AlbumsPage.orderKey)
    try await settle()
    core.library.withLock { $0.holdsWhole = false }
    try await settle()
    // News, not Try Again, which would read in any case.
    hear(.readPageAgain)
    let pause = Duration.milliseconds(1_500)
    try await until { waits.all == [pause] }
    waits.pass(pause)
    try await until { count("albums title") == 2 }
  }

  @Test("news during a start that is all there is, are read")
  func newsDuringACompleteStart() async throws {
    core.library.withLock {
      $0.albums = Array($0.albums.prefix(3))
      $0.holdsStart = true
    }
    let (window, _) = window(AlbumsPage())
    defer { window.close() }
    try await until { count("albums start title") == 1 }
    hear(.readPageAgain)
    try await until { music.changes == 1 }
    try await settle()
    core.library.withLock { $0.holdsStart = false }
    try await until { waits.all == [.milliseconds(1_500)] }
    waits.pass(.milliseconds(1_500))
    try await until { count("albums title") == 1 }
  }

  @Test("Try Again ends a read that hangs, and reads at once")
  func tryAgainEndsAHangingRead() async throws {
    core.library.withLock { $0.holdsWhole = true }
    let (window, _) = window(AlbumsPage())
    defer { window.close() }
    try await until { count("albums title") == 1 }
    music.refresh()
    try await until { count("albums title") == 2 }
    try await settle()
    #expect(count("albums title") == 2 && waits.all.isEmpty)
    core.library.withLock { $0.holdsWhole = false }
    try await until { shown() == 400 }
  }

  @Test("a start that fails after the whole list came leaves the list")
  func lateStartFails() async throws {
    core.library.withLock { ($0.holdsStart, $0.startError) = (true, .NoAnswer) }
    let late = Task {
      await music.read(\.allArtists, start: ArtistGroup.start) { try await $0.artists() }
    }
    try await until { count("artists start") == 1 }
    await music.read(\.allArtists) { try await $0.artists() }
    core.library.withLock { $0.holdsStart = false }
    await late.value
    #expect(music.pages.allArtists.value?.count == 400 && music.pages.allArtists.failure == nil)
  }

  @Test("a start that comes after the whole list is dropped")
  func lateStart() async throws {
    core.library.withLock { $0.holdsStart = true }
    let late = Task {
      await music.read(\.allArtists, start: ArtistGroup.start) { try await $0.artists() }
    }
    try await until { count("artists start") == 1 }
    await music.read(\.allArtists) { try await $0.artists() }
    core.library.withLock { $0.holdsStart = false }
    await late.value
    #expect(music.pages.allArtists.value?.count == 400 && !music.pages.allArtists.isStart)
    #expect(count("artists") == 1)
  }

  @Test("a start that fails says so, and the whole list is not asked for")
  func startFails() async throws {
    core.library.withLock { $0.startError = .NoAnswer }
    await music.read(\.allArtists, start: ArtistGroup.start) { try await $0.artists() }
    #expect(music.pages.allArtists.failure == Words.of(read: ReadError.NoAnswer))
    #expect(count("artists") == 0)
  }

  @Test("a start that is all there is, is not read again", arguments: [0, 3, 120])
  func smallLibrary(size: Int) async throws {
    core.library.withLock {
      $0.albums = Array($0.albums.prefix(size))
      $0.artists = Array($0.artists.prefix(size))
    }
    let (albums, _) = window(AlbumsPage())
    defer { albums.close() }
    let (artists, _) = window(ArtistsPage())
    defer { artists.close() }
    try await until { shown() == size && music.pages.allArtists.value?.count == size }
    try await settle()
    #expect(!music.pages[albums: .title].isStart && !music.pages.allArtists.isStart)
    #expect(count("albums title") == 0 && count("artists") == 0)
    // News are read all the same.
    music.refresh()
    try await until { count("albums title") == 1 && count("artists") == 1 }
  }

  private var groups: [ArtistGroup] { ArtistGroup.of(music.pages.allArtists.value ?? [], filter: "") }

  @Test("a letter that the start does not have waits for the whole list and then goes there")
  func letterJump() async throws {
    core.library.withLock { $0.holdsWhole = true }
    let jump = ArtistJump()
    let (window, host) = window(ArtistsPage(jump: jump))
    defer { window.close() }
    try await until { music.pages.allArtists.isStart && height(host) > 700 }
    jump.type("zed 35", in: groups, isStart: true)
    #expect(jump.target == nil)
    core.library.withLock { $0.holdsWhole = false }
    try await until { offset(host) > 4_000 }
    #expect(jump.target?.artistID == "zed 350")
  }

  @Test("a letter that the start has goes there at once, and stays when the rest comes")
  func letterJumpInTheStart() async throws {
    core.library.withLock { $0.holdsWhole = true }
    let jump = ArtistJump()
    let (window, host) = window(ArtistsPage(jump: jump))
    defer { window.close() }
    try await until { music.pages.allArtists.isStart && height(host) > 700 }
    jump.type("artist 60", in: groups, isStart: true)
    #expect(jump.target?.artistID == "artist 60")
    try await until { offset(host) > 500 }
    let before = try await rest(host)
    let short = height(host)
    core.library.withLock { $0.holdsWhole = false }
    try await until { !music.pages.allArtists.isStart && height(host) > short }
    try await settle()
    #expect(offset(host) == before)
    #expect(jump.target?.number == 1)
  }

  private func key(_ character: String, in window: NSWindow) throws {
    let key = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
      windowNumber: window.windowNumber, context: nil, characters: character,
      charactersIgnoringModifiers: character, isARepeat: false, keyCode: 0)
    window.sendEvent(try #require(key))
  }

  @Test("letters typed on the page that the start does not have wait for the whole list")
  func typedKeysWait() async throws {
    core.library.withLock { $0.holdsWhole = true }
    let jump = ArtistJump()
    let (window, host) = window(ArtistsPage(jump: jump))
    defer { window.close() }
    try await until { music.pages.allArtists.isStart && height(host) > 700 }
    try await settle()
    for character in "zed 35" { try key(String(character), in: window) }
    try await until { jump.isOpen(at: .distantPast) }
    try await settle()
    #expect(jump.target == nil)
    core.library.withLock { $0.holdsWhole = false }
    try await until { offset(host) > 4_000 }
    #expect(jump.target?.artistID == "zed 350")
  }

  /// Types for an artist of the rest, lets `leave` happen, and then the rest comes: no jump.
  private func forgets(_ leave: (NSView) async throws -> Void, at place: SourceLocation = #_sourceLocation) async throws
  {
    core.library.withLock { $0.holdsWhole = true }
    let jump = ArtistJump()
    let (window, host) = window(ArtistsPage(jump: jump))
    defer { window.close() }
    try await until { music.pages.allArtists.isStart && height(host) > 700 }
    jump.type("zed 35", in: groups, isStart: true)
    try await leave(host)
    let before = try await rest(host)
    core.library.withLock { $0.holdsWhole = false }
    try await until { !music.pages.allArtists.isStart }
    try await settle()
    #expect(jump.target == nil, sourceLocation: place)
    #expect(offset(host) == before, sourceLocation: place)
  }

  @Test("a letter that waits is forgotten when the user scrolls")
  func forgottenByAScroll() async throws {
    try await forgets { host in try scroll(host, to: 500) }
  }

  @Test("a letter that waits is forgotten when the filter changes")
  func forgottenByTheFilter() async throws {
    try await forgets { host in
      let field = try #require(find(NSSearchField.self, in: host))
      field.stringValue = "zed"
      field.sendAction(field.action, to: field.target)
      try await settle()
    }
  }

  @Test("a letter that waits is forgotten when the user goes to another page")
  func forgottenByAnotherPage() async throws {
    try await forgets { _ in
      navigation.open(.artist(ArtistStub(core.library.withLock { $0.artists[0] })))
      try await settle()
    }
  }

  @Test("the filter searches the whole list, and waits for it before it says that nothing is found")
  func filter() async throws {
    core.library.withLock { $0.holdsWhole = true }
    let (window, host) = window(ArtistsPage())
    defer { window.close() }
    try await until { music.pages.allArtists.isStart && find(NSSearchField.self, in: host) != nil }
    let field = try #require(find(NSSearchField.self, in: host))
    field.stringValue = "nobody"
    field.sendAction(field.action, to: field.target)
    // The spinner stands where "nothing found" would be.
    try await until { find(NSProgressIndicator.self, in: host) != nil }
    core.library.withLock { $0.holdsWhole = false }
    try await until { find(NSProgressIndicator.self, in: host) == nil }
  }
}
