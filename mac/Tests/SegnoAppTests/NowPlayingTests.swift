import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// When Now Playing opens and closes (REQ-QUE-11).
@Suite("Now Playing")
@MainActor
struct NowPlayingTests {
  private let folder = TestFolder()
  private let window = NSWindow(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)

  private func nowPlaying(inFront: Duration = .seconds(60), behind: Duration = .seconds(15), plays: Bool = true) throws
    -> NowPlaying
  {
    let nowPlaying = NowPlaying(settings: try folder.settings(), inFront: inFront, behind: behind)
    nowPlaying.window = window
    nowPlaying.follow(hasSong: true)
    nowPlaying.follow(plays: plays)
    return nowPlaying
  }

  private func block(_ seconds: TimeInterval) { Thread.sleep(forTimeInterval: seconds) }

  @Test("it opens only with a song, stays when that is paused, and closes when there is none any more")
  func song() throws {
    let nowPlaying = NowPlaying(settings: try folder.settings())
    nowPlaying.open()
    #expect(!nowPlaying.isShown)
    nowPlaying.follow(hasSong: true)
    nowPlaying.toggle()
    #expect(nowPlaying.isShown && nowPlaying.coversPage)
    nowPlaying.follow(plays: false)
    #expect(nowPlaying.isShown)
    nowPlaying.follow(hasSong: false)
    #expect(!nowPlaying.isShown)
  }

  @Test("Esc first folds the volume, then clears the list's selection, then closes")
  func escape() throws {
    let nowPlaying = try nowPlaying()
    nowPlaying.open()
    nowPlaying.showsVolume = true
    var isSelected = true
    nowPlaying.clearSelection = {
      defer { isSelected = false }
      return isSelected
    }
    nowPlaying.escape()
    #expect(nowPlaying.isShown && !nowPlaying.showsVolume && isSelected)
    nowPlaying.escape()
    #expect(nowPlaying.isShown && !isSelected)
    nowPlaying.escape()
    #expect(!nowPlaying.isShown)
  }

  @Test("it opens by itself while music plays, and again after it was closed")
  func opensItself() async throws {
    let nowPlaying = try nowPlaying(inFront: .milliseconds(20), plays: false)
    #expect(!nowPlaying.isShown)
    nowPlaying.follow(plays: true)
    #expect(try await eventually { nowPlaying.isShown })
    nowPlaying.close()
    #expect(try await eventually { nowPlaying.isShown })
  }

  @Test("the wait behind another app is shorter, also when it had begun")
  func behind() async throws {
    let nowPlaying = try nowPlaying(behind: .milliseconds(20))
    nowPlaying.follow(isActive: false)
    #expect(try await eventually { nowPlaying.isShown })
  }

  @Test("a click, a key or a scroll starts the wait again, and so does this app when it is in front again")
  func waitsAgain() async throws {
    let ways: [(NowPlaying) -> Void] = [
      { $0.touched() },
      {
        $0.follow(isActive: false)
        $0.follow(isActive: true)
      },
    ]
    for (index, way) in ways.enumerated() {
      let nowPlaying = try nowPlaying(inFront: .milliseconds(1_500), behind: .milliseconds(100))
      // Nothing else runs meanwhile, so it cannot have opened, however slow the machine is.
      block(0.05)
      try #require(!nowPlaying.isShown)
      let start = ContinuousClock.now
      way(nowPlaying)
      #expect(try await eventually { nowPlaying.isShown })
      #expect(ContinuousClock.now - start >= .milliseconds(1_500), "\(index)")
    }
  }

  @Test("it does not open over a menu, a popover or a sheet, in the Dock, without music, or when that is set")
  func staysAway() async throws {
    final class Popover: NSWindow {
      override var isVisible: Bool { true }
    }
    /// With a sheet, or in the Dock.
    final class Busy: NSWindow {
      var question: NSWindow?
      override var attachedSheet: NSWindow? { question }
      override var isMiniaturized: Bool { question == nil }
    }
    let docked = Busy(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
    let asking = Busy(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
    asking.question = window
    let popover = Popover(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
    let other = NSWindow(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
    other.addChildWindow(popover, ordered: .above)
    defer { other.removeChildWindow(popover) }
    let ways: [(NowPlaying) -> Void] = [
      { $0.menuIsOpen = true }, { $0.window = other }, { $0.window = nil }, { $0.follow(plays: false) },
      { $0.follow(hasSong: false) }, { $0.window = docked }, { $0.window = asking }, { $0.opensItself = false },
    ]
    let away = try ways.map { way in
      let nowPlaying = try nowPlaying(inFront: .milliseconds(20))
      way(nowPlaying)
      nowPlaying.touched()
      return nowPlaying
    }
    // The setting was the last one, because whoever begins after it has it too.
    try folder.settings().removeObject(forKey: NowPlaying.opensItselfKey)
    // One that may open waited longer than they did.
    let free = try nowPlaying(inFront: .milliseconds(60))
    #expect(try await eventually { free.isShown })
    for (index, nowPlaying) in away.enumerated() { #expect(!nowPlaying.isShown, "\(index)") }
    // It holds its window weakly, and without one it would not open either.
    #expect(away.suffix(3).map(\.window) == [docked, asking, window])
    // When the menu is closed the wait begins anew.
    away[0].menuIsOpen = false
    #expect(try await eventually { away[0].isShown })
  }

  @Test("whether it opens by itself is remembered")
  func remembered() throws {
    let nowPlaying = try nowPlaying()
    #expect(nowPlaying.opensItself)
    nowPlaying.opensItself = false
    #expect(!NowPlaying(settings: try folder.settings()).opensItself)
  }

  @Test("a step of the library is taken beneath it, then it closes; ‹ only closes it")
  func steps() async throws {
    let nowPlaying = try nowPlaying()
    let navigation = LibraryNavigation(nowPlaying: nowPlaying)
    let album = LibraryRoute.album(AlbumStub(id: "al1"))
    // The second time the page is there already.
    for _ in 0..<2 {
      nowPlaying.open()
      navigation.open(album)
      #expect(navigation.path == [album] && nowPlaying.isShown)
      #expect(try await eventually { !nowPlaying.isShown })
    }
    // It arrives under the fade, not with a movement of its own.
    #expect(navigation.lastStep?.arrival(reduceMotion: false) == nil)
    nowPlaying.open()
    #expect(navigation.canGoBack)
    navigation.back()
    #expect(navigation.path == [album] && !nowPlaying.isShown)
    nowPlaying.open()
    navigation.select(.home)
    #expect(navigation.path.isEmpty)
    #expect(try await eventually { !nowPlaying.isShown })
    // A search over it.
    let search = LibrarySearch()
    search.query = "a"
    search.queryChanged(navigation)
    nowPlaying.open()
    search.query = "ab"
    search.queryChanged(navigation)
    #expect(try await eventually { !nowPlaying.isShown })
  }

  @Test("in full screen the toolbar over the window is no popover, but what is open from it is")
  func fullScreen() throws {
    /// As AppKit has it there: a window of its own, with the close button.
    final class Over: NSWindow {
      override var isVisible: Bool { true }
    }
    final class FullScreen: NSWindow {
      let bar = Over(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
      let button = NSButton()
      override func standardWindowButton(_ kind: ButtonType) -> NSButton? { button }
    }
    let window = FullScreen(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
    let popover = Over(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
    window.bar.contentView?.addSubview(window.button)
    window.addChildWindow(window.bar, ordered: .above)
    defer { window.removeChildWindow(window.bar) }
    #expect(!window.hasPopover)
    for parent in [window, window.bar] {
      parent.addChildWindow(popover, ordered: .above)
      #expect(window.hasPopover)
      parent.removeChildWindow(popover)
    }
    #expect(!window.hasPopover)
  }

  @Test("a popover, a sheet, and an alert on that sheet belong to the window")
  func windowsOverIt() {
    final class Sheet: NSWindow {
      var asker: NSWindow?
      override var sheetParent: NSWindow? { asker }
    }
    func sheet(on window: NSWindow) -> NSWindow {
      let sheet = Sheet(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
      sheet.asker = window
      return sheet
    }
    let popover = NSWindow(contentRect: .zero, styleMask: [], backing: .buffered, defer: true)
    window.addChildWindow(popover, ordered: .above)
    defer { window.removeChildWindow(popover) }
    let asking = sheet(on: window)
    for over in [window, popover, asking, sheet(on: asking), sheet(on: popover)] { #expect(over.isOver(window)) }
    #expect(!window.isOver(popover) && !window.isOver(asking))
  }

  @Test("a scroll changes the volume by a step, louder upwards whichever way the wheel is set")
  func scroll() {
    func volume(_ from: Double, _ delta: Double, isPrecise: Bool = false, isInverted: Bool = false) -> Double {
      (VolumeScroll.volume(from: from, by: delta, isPrecise: isPrecise, isInverted: isInverted) * 1_000).rounded()
        / 1_000
    }
    #expect(volume(0.5, 1) == 0.55)
    #expect(volume(0.5, -1, isInverted: true) == 0.55)
    #expect(volume(0.5, -10, isPrecise: true) == 0.45)
    #expect(volume(0.98, 3) == 1)
    #expect(volume(0.02, -3) == 0)
  }
}

/// Where the parts of Now Playing are.
@Suite("Now Playing's layout")
@MainActor
struct NowPlayingLayoutTests {
  private func layout(_ width: CGFloat, _ height: CGFloat) -> NowPlayingLayout {
    NowPlayingLayout(CGSize(width: width, height: height))
  }

  @Test("the height gives the cover, and the list takes the rest; too narrow for both, the player stands alone")
  func page() {
    #expect(NowPlayingLayout.underCover == 184)
    #expect(layout(1_280, 808).cover == 544 && layout(1_280, 808).list == 440)
    #expect(layout(1_232, 760).cover == 496)
    #expect(layout(1_680, 1_000).cover == 600 && layout(1_680, 1_000).list == 440)
    let least = layout(824, 808)
    #expect(least.hasList && least.cover == 360 && least.list == 320)
    #expect(!layout(816, 808).hasList && layout(816, 808).cover == 480)
    // A low window has a small cover with and without the list.
    #expect(layout(1_280, 548).hasList && layout(1_280, 548).cover == 284)
    for width in stride(from: LibraryView.least.width, through: 1_400, by: 4) {
      #expect(layout(width, 548).cover == 284, "\(width)")
    }
  }

  @Test("the transport fits every cover, with a DJ's two buttons at its ends")
  func transport() {
    #expect(NowPlayingControlsLayout.step(cover: 544) == 88)
    #expect(NowPlayingControlsLayout.step(cover: 284) == 62)
    #expect(NowPlayingControlsLayout.look(cover: 544).gap == 38)
    for cover in stride(from: CGFloat(284), through: NowPlayingLayout.mostCover, by: 1) {
      let look = NowPlayingControlsLayout.look(cover: cover)
      let half = look.play.frame / 2 + look.gap + look.side.frame + look.wingGap + look.wing.frame
      #expect(look.gap >= 0 && look.wingGap >= 0 && 2 * half <= cover, "\(cover)")
      #expect(half - look.wing.frame / 2 == 2 * NowPlayingControlsLayout.step(cover: cover))
    }
    // The strip that catches clicks has the line in its middle.
    #expect(NowPlayingControlsLayout.seek + 12 == NowPlayingControlsLayout.line + 2)
    #expect(NowPlayingControlsLayout.height == 112)
  }

  @Test("the toolbar gives way by the window's width")
  func toolbar() {
    typealias Layout = NowPlayingToolbarLayout
    let cases: [(CGFloat, Layout.Sections, Bool, CGFloat)] = [
      (1_280, .words, true, 120), (1_000, .words, true, 120), (999, .symbols, true, 96), (900, .symbols, true, 96),
      (899, .symbols, false, 88), (700, .symbols, false, 88), (699, .none, false, 80), (600, .none, false, 80),
    ]
    for (width, sections, names, slider) in cases {
      let layout = Layout(width: width)
      #expect(layout.sections == sections && layout.showsNames == names && layout.slider == slider, "\(width)")
    }
  }
}

/// The run that plays, and how its rows fit.
@Suite("Now Playing's list")
@MainActor
struct UpNextTests {
  /// Album A, two songs alone, album B.
  private let queue = QueueRows([
    .sample(0, "A"), .sample(1, "A"), .sample(2, "A"), .sample(3, "X"), .sample(4, "Y"), .sample(5, "B"),
    .sample(6, "B"), .sample(7, "B"),
  ])
  private let discs = QueueRows([
    .sample(0, "D", disc: 1), .sample(1, "D", disc: 1), .sample(2, "D", disc: 2), .sample(3, "D", disc: 2),
  ])

  @Test("an album: its own songs only, and a drop below them goes before the next run")
  func album() {
    let list = UpNext(queue, current: 1)
    #expect(list.kind == .album("Album") && list.isAlbum)
    #expect(list.rows.map(\.id) == [.song(0), .song(1), .song(2)])
    #expect(list.facts == "3 songs · 10m")
    #expect(list.target(row: 0) == 0 && list.target(row: 3) == 3)
    #expect(list.target(row: 1, dragging: [1, 2]) == 3)
    #expect(UpNext(queue, current: 7).target(row: 3) == nil)
    #expect(list.headers.isEmpty)
    // Nothing plays: the queue starts there again.
    #expect(UpNext(queue, current: nil).rows.map(\.id) == list.rows.map(\.id))
    #expect(UpNext(QueueRows(), current: nil).rows.isEmpty)
  }

  @Test("an album's discs keep their headings, and those alone may be selected")
  func discHeadings() {
    let list = UpNext(discs, current: 3)
    #expect(list.rows.map(\.id) == [.disc(0), .song(0), .song(1), .disc(2), .song(2), .song(3)])
    #expect(list.headers == [.disc(0), .disc(2)])
  }

  @Test("songs that stand alone are one run, up to the next album")
  func singles() {
    let list = UpNext(queue, current: 4)
    #expect(list.kind == .upNext && list.name == nil && list.word == "Up Next")
    #expect(list.rows.map(\.id) == [.song(3), .song(4)])
    #expect(list.target(row: 2) == 5)
  }

  @Test("a playlist is one run with all its songs, whatever albums are in it")
  func playlist() {
    for current in [0, 3, 7] {
      let list = UpNext(queue, current: current, playlist: "Road Trip", album: .sample("A") { $0.year = 2001 })
      #expect(list.kind == .playlist && list.name == "Road Trip" && list.year == nil)
      #expect(list.rows.map(\.id) == (0..<8).map(QueueRowID.song))
      #expect(list.rows.allSatisfy { if case .single = $0.content { true } else { false } })
      #expect(list.target(row: 8) == nil && list.headers.isEmpty)
    }
    #expect(UpNext(queue, current: 0, playlist: " ").kind == .album("Album"))
  }

  @Test("the album's page gives its word, its year, and the length of a whole album")
  func page() {
    func list(_ change: @escaping (inout Album) -> Void) -> UpNext {
      UpNext(queue, current: 0, album: .sample("A", change))
    }
    let whole = list { album in
      (album.releaseTypes, album.year, album.originalYear) = (["album", "live"], 2_010, 2_004)
      (album.songCount, album.durationMs) = (3, 1_830_000)
    }
    #expect(whole.kind == .album("Live") && whole.year == 2_004 && whole.facts == "3 songs · 31m")
    #expect(list { ($0.songCount, $0.durationMs) = (12, 4_000_000) }.facts == "3 songs · 10m")
    // Another album's page says nothing about this one.
    #expect(UpNext(queue, current: 0, album: .sample("B") { $0.year = 1_999 }).year == nil)
  }

  @Test("the numbers' column is as wide as the highest number of the run")
  func digits() {
    func queue(_ tracks: ClosedRange<UInt32>) -> QueueRows {
      QueueRows(
        tracks.map { track in
          var song = QueueSong.sample(Int(track), "A")
          song.song?.track = track
          return song
        })
    }
    #expect(UpNext(queue(1...9), current: 1).digits == 1)
    #expect(UpNext(queue(1...10), current: 1).digits == 2)
    #expect(UpNext(queue(98...104), current: 98).digits == 3)
    #expect(UpNextMetrics.numbers(digits: 3) == (3 * UpNextMetrics.digit).rounded(.up))
    #expect(5..<9 ~= UpNextMetrics.digit)
  }

  @Test("songs have one height, and a list that is too long scrolls")
  func fit() {
    func rows(_ songs: Int, isSingle: Bool = false) -> [QueueRow] {
      (0..<songs).map { index in
        let song = QueueSong.sample(index, "A")
        return QueueRow(id: .song(index), content: isSingle ? .single(song) : .song(song), songs: [index])
      }
    }
    func check(_ rows: [QueueRow], _ height: CGFloat, _ song: CGFloat, scrolls: Bool = false) {
      let fit = UpNextFit(rows, height: height)
      #expect(fit.song == song && fit.scrolls == scrolls, "\(rows.count) in \(height)")
    }
    check(rows(11), 400, 36)
    check(rows(12), 400, 36, scrolls: true)
    check(rows(40), 400, 36, scrolls: true)
    check(rows(10, isSingle: true), 480, 48)
    check(rows(11, isSingle: true), 480, 48, scrolls: true)
    // Not measured yet.
    check(rows(30), 0, 36)
    let heights: [CGFloat] = [24, 36, 36, 40, 36, 36]
    let withDiscs = UpNextFit(UpNext(discs, current: 0).rows, height: 208)
    #expect(withDiscs.heights == heights && !withDiscs.scrolls)
    #expect(UpNextFit(UpNext(discs, current: 0).rows, height: 207).scrolls)
  }

  @Test("the list goes along with whoever saw the last song, when the next one is not in sight")
  func goesAlong() {
    // From song 0 to 7 all are whole, and 8 is half in sight.
    func goes(_ last: Int, _ next: Int) -> Bool {
      func place(_ row: Int) -> ClosedRange<CGFloat> { CGFloat(10 + row * 36)...CGFloat(46 + row * 36) }
      return ListPlace.goesAlong(from: place(last), to: place(next), shown: 10...316)
    }
    #expect(!goes(3, 4) && !goes(7, 0))
    #expect(goes(7, 8) && goes(0, -1) && goes(8, 9))
    // Scrolled away, also when the next one is there.
    #expect(!goes(-1, 13) && !goes(9, 10) && !goes(-1, 0))
  }

  @Test("scrolled to its end, the list rests on the edge of a row")
  func endRoom() {
    func fit(_ songs: Int) -> UpNextFit {
      UpNextFit(
        (0..<songs).map {
          QueueRow(id: .song($0), content: .single(.sample($0, "A")), songs: [$0])
        }, height: 588)
    }
    #expect(fit(15).endRoom(in: 588, clear: 14, least: 24) == 60)
    // For the least room one row less is shown whole.
    #expect(fit(15).endRoom(in: 588, clear: 0, least: 24) == 60)
  }
}

/// The page itself, with the core's words.
@Suite("Now Playing's page")
@MainActor
final class NowPlayingPageTests {
  private let asked = Notes()
  private let core: FakeCore
  private let music: Music
  private let hear: (Update) -> Void
  private let nowPlaying: NowPlaying
  private let column: QueueColumn
  private let folder = TestFolder()
  private var window: NSWindow?

  init() throws {
    let core = FakeCore(asked.note)
    self.core = core
    var heard: (any Listener)?
    music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      start: { listener in
        heard = listener
        return core
      }, signedOut: { _ in })
    let listener = try #require(heard)
    hear = { listener.update(update: $0) }
    nowPlaying = NowPlaying(settings: try folder.settings())
    column = QueueColumn(settings: try folder.settings(), nowPlaying: nowPlaying)
  }

  isolated deinit { window?.close() }

  private func say(_ items: [String], at index: UInt32, _ change: (inout Queue) -> Void = { _ in }) async throws {
    var live = Live.sample(state: .paused)
    live.queue = .sample(items, albums: items.map { String($0.prefix(1)) }, at: index)
    live.queue?.now = Now(
      songId: items[Int(index)], title: "Song", artistName: "Epica", artistId: nil,
      albumId: String(items[Int(index)].prefix(1)), albumName: "", year: nil, cover: nil, durationMs: 0, albumRating: 0)
    live.queue.map { queue in
      var queue = queue
      change(&queue)
      live.queue = queue
    }
    let songs = Set(items).map { id in
      var song = Song.sample(id)
      song.albumId = String(id.prefix(1))
      return song
    }
    let before = music.changes
    hear(.live(live: live))
    hear(.songs(songs: songs, missing: []))
    hear(.readPageAgain)
    try #require(try await eventually { music.changes > before })
  }

  private func show(_ size: CGSize = CGSize(width: 1_280, height: 808)) async throws -> NSTableView? {
    nowPlaying.follow(hasSong: true)
    nowPlaying.open()
    let host = NSHostingView(
      rootView: NowPlayingPage().environment(music).environment(music.theme).environment(column).environment(nowPlaying)
        .environment(LibraryNavigation()))
    let window = NSWindow(
      contentRect: CGRect(origin: .zero, size: size), styleMask: [], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    self.window = window
    try await settle()
    func table(in view: NSView) -> NSTableView? {
      view as? NSTableView ?? view.subviews.lazy.compactMap(table).first
    }
    return table(in: host)
  }

  private func settle() async throws {
    for _ in 0..<3 {
      window?.contentView?.layoutSubtreeIfNeeded()
      try await Task.sleep(for: .milliseconds(50))
    }
  }

  private func songs(_ album: String, _ count: Int) -> [String] { (0..<count).map { "\(album)\($0)" } }

  @Test("it shows the album that plays, reads its page, and follows to the next one")
  func followsTheAlbum() async throws {
    core.library.withLock { $0.pages["A"] = AlbumPage(album: .sample("A"), songs: []) }
    let items = songs("A", 12) + songs("B", 5)
    try await say(items, at: 3)
    let table = try #require(try await show())
    #expect(table.numberOfRows == 12)
    #expect(try await eventually { asked.all.contains("album A") && music.pages[album: "A"].value != nil })
    table.selectRowIndexes([1], byExtendingSelection: false)
    try await settle()
    // Another song of it, and its selection stays.
    try await say(items, at: 4)
    try await settle()
    #expect(table.selectedRowIndexes == [1])
    try await say(items, at: 12)
    #expect(try await eventually { table.numberOfRows == 5 })
    // What is gone from the list is not selected unseen.
    #expect(try await eventually { !nowPlaying.clearSelection() })
    #expect(asked.all.contains("album B"))
  }

  @Test("beside its list it takes music too")
  func takesDrops() async throws {
    try await say(songs("A", 12), at: 3)
    // So narrow that there is no list.
    #expect(try await show(CGSize(width: 700, height: 600)) == nil)
    func takes(_ view: NSView) -> Bool { !view.registeredDraggedTypes.isEmpty || view.subviews.contains(where: takes) }
    #expect(takes(try #require(window?.contentView)))
  }

  @Test("Esc finds what is selected in the list")
  func escape() async throws {
    try await say(songs("A", 12), at: 3)
    let table = try #require(try await show())
    table.selectRowIndexes([2, 3], byExtendingSelection: false)
    try await settle()
    nowPlaying.escape()
    #expect(nowPlaying.isShown)
    #expect(try await eventually { table.selectedRowIndexes.isEmpty })
    nowPlaying.escape()
    #expect(!nowPlaying.isShown)
  }

  @Test("a long playlist rests with the playing song a third down, on the edge of a row, and goes along with it")
  func longPlaylist() async throws {
    let items = songs("A", 200)
    try await say(items, at: 100) { ($0.playlistId, $0.name) = ("p", "Road Trip") }
    let table = try #require(try await show())
    #expect(table.numberOfRows == 201)
    func place(_ row: Int) -> CGFloat { table.rect(ofRow: row).minY - table.visibleRect.minY }
    #expect(try await eventually { (120...300).contains(place(100)) })
    // The first row that is whole, below the fade.
    #expect(
      try await eventually { (0..<200).contains { abs(place($0) - 10) < 2 } },
      "\(table.rowHeight) \(table.usesAutomaticRowHeights) \(table.visibleRect) \([0,1,50,90,95,96,97,98,99,100,101,105,110,120].map { ($0, table.rect(ofRow: $0).minY, table.rect(ofRow: $0).height) })"
    )
    try await say(items, at: 150) { ($0.playlistId, $0.name) = ("p", "Road Trip") }
    #expect(try await eventually { (120...300).contains(place(150)) }, "\(place(150)) \(place(100)) \(place(0))")
    // The next one is in sight, so nothing moves.
    try await settle()
    let before = place(150)
    try await say(items, at: 151) { ($0.playlistId, $0.name) = ("p", "Road Trip") }
    try await settle()
    #expect(abs(place(150) - before) < 2)
    // Nor when the song that plays is removed: the next one takes its place.
    var fewer = items
    fewer.remove(at: 151)
    let last = place(151)
    try await say(fewer, at: 151) { ($0.playlistId, $0.name) = ("p", "Road Trip") }
    #expect(try await eventually { table.numberOfRows == 200 })
    try await settle()
    #expect(abs(place(151) - last) < 2)
    // Whoever scrolled away is left alone.
    table.scrollRowToVisible(0)
    try await say(items, at: 152) { ($0.playlistId, $0.name) = ("p", "Road Trip") }
    try await settle()
    #expect(place(0) >= 0)
    column.goToCurrentSong()
    #expect(nowPlaying.isShown)
  }

  /// The list draws every row to count it, and for each one again, when a row may be more or less than one view.
  @Test("a playlist of thousands of songs is there at once")
  func thousands() async throws {
    try await say(songs("A", 3_000), at: 1_500) { ($0.playlistId, $0.name) = ("p", "Road Trip") }
    let start = ContinuousClock.now
    let table = try #require(try await show())
    #expect(table.numberOfRows == 3_001 && ContinuousClock.now - start < .seconds(5))
  }

  @Test("in a narrow window the player stands alone")
  func narrow() async throws {
    try await say(songs("A", 12), at: 3)
    #expect(try await show(CGSize(width: 700, height: 600)) == nil)
    #expect(!nowPlaying.showsList)
  }
}
