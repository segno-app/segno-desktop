import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// The capsule and its notices in a window that nobody sees, with the mouse as macOS would send it.
@Suite(.serialized) @MainActor
final class PlayerViewTests {
  private let asked = Notes()
  private let waits = TestWaits()
  private let core: FakeCore
  private let music: Music
  private let folder = TestFolder()
  private let nowPlaying: NowPlaying
  private var ear: (any Listener)?
  private var window: NSWindow?

  init() throws {
    let core = FakeCore(asked.note)
    var ear: (any Listener)?
    self.core = core
    music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      wait: waits.wait,
      start: { listener in
        ear = listener
        return core
      }, signedOut: { _ in })
    self.ear = ear
    nowPlaying = NowPlaying(settings: try folder.settings())
  }

  isolated deinit { window?.close() }

  private func say(_ updates: Update...) async throws {
    let before = music.changes
    for update in updates + [.readPageAgain] { ear?.update(update: update) }
    try #require(try await eventually { music.changes > before })
  }

  /// As if it were in front, which no window of a test may be.
  private final class KeyWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    /// Else macOS beeps for a key that no view takes, on the Mac that the tests run on.
    override func noResponder(for eventSelector: Selector) {}
  }

  private func show(
    _ view: some View, width: CGFloat = 600, height: CGFloat = 200, nowPlaying other: NowPlaying? = nil,
    in kind: NSWindow.Type = NSWindow.self
  ) {
    let host = NSHostingView(
      rootView: view.frame(width: width, height: height, alignment: .bottom)
        .environment(music).environment(music.theme).environment(other ?? nowPlaying))
    let window = kind.init(
      contentRect: CGRect(x: -5_000, y: -5_000, width: width, height: height), styleMask: [], backing: .buffered,
      defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    // Only a window that is on the screen list gets clicks. This one is clear, behind all others and off every screen.
    window.alphaValue = 0
    window.orderBack(nil)
    host.layoutSubtreeIfNeeded()
    self.window = window
  }

  /// `x` and `y` from the window's lower left.
  private func mouse(_ type: NSEvent.EventType, _ x: CGFloat, _ y: CGFloat) throws {
    let window = try #require(window)
    let event = try #require(
      NSEvent.mouseEvent(
        with: type, location: CGPoint(x: x, y: y), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
    window.sendEvent(event)
  }

  private func click(_ x: CGFloat, _ y: CGFloat) throws {
    try mouse(.leftMouseDown, x, y)
    try mouse(.leftMouseUp, x, y)
  }

  private func playing(_ station: String? = nil) -> Live {
    let place = Place(positionMs: 0, at: 0, running: true, durationMs: 200_000)
    let here = Here(index: 1, songId: "s2", place: place, playing: true, gain: nil)
    return .sample(state: .playing, here: here, holder: "mac", station: station)
  }

  /// The capsule is 572 wide in 600, and its middle 16 + 23 above the window's foot.
  private let middle: CGFloat = 39
  private let previous: CGFloat = 14 + 12 + 26 + 4 + 14
  private let volume: CGFloat = 14 + 572 - 14 - 14

  /// Else an open search field pushes the queue's items into ».
  @Test func thePagesPartOfTheToolbarComesAfterTheQueues() async throws {
    try await say(.live(live: playing()))
    var came: [NSToolbarItem] = []
    let watch = NotificationCenter.default.publisher(for: NSToolbar.willAddItemNotification).sink {
      if let item = $0.userInfo?["item"] as? NSToolbarItem { came.append(item) }
    }
    defer { watch.cancel() }
    let settings = try folder.settings()
    let host = NSHostingController(
      rootView: LibraryView(
        music: music, navigation: LibraryNavigation(nowPlaying: nowPlaying), search: LibrarySearch(),
        queueColumn: QueueColumn(settings: settings, nowPlaying: nowPlaying), nowPlaying: nowPlaying
      ).frame(width: 1_280, height: 800))
    host.sceneBridgingOptions = .toolbars
    let window = NSWindow(contentViewController: host)
    window.isReleasedWhenClosed = false
    self.window = window
    func place(_ item: NSToolbarItem?) -> Int? { came.firstIndex { $0 === item } }
    #expect(
      try await eventually {
        let items = window.toolbar?.items ?? []
        guard let first = place(items.first), let last = place(items.last) else { return false }
        return items.last is NSSearchToolbarItem && first > last
      }, "\(came.map(\.itemIdentifier.rawValue))")
  }

  /// What `NowPlaying` goes by comes from the window that the pages are in (REQ-QUE-11).
  @Test func nowPlayingFollowsTheWindow() async throws {
    let center = NotificationCenter.default
    let still = NowPlaying(settings: try folder.settings(), inFront: .seconds(2), behind: .seconds(2))
    try await say(.live(live: playing()))
    show(PlayingFollower(), nowPlaying: still, in: KeyWindow.self)
    let window = try #require(window)
    #expect(try await eventually { still.hasSong && still.window === window })

    // A click anywhere in the window starts the wait again.
    func send(_ type: NSEvent.EventType) throws {
      let event = try #require(
        type == .keyDown
          ? NSEvent.keyEvent(
            with: type, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber,
            context: nil, characters: "\u{1B}", charactersIgnoringModifiers: "\u{1B}", isARepeat: false, keyCode: 53)
          : NSEvent.mouseEvent(
            with: type, location: CGPoint(x: 5, y: 5), modifierFlags: [], timestamp: 0,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
      NSApplication.shared.sendEvent(event)
    }
    try await Task.sleep(for: .milliseconds(100))
    try #require(!still.isShown)
    let start = ContinuousClock.now
    try send(.rightMouseDown)
    #expect(try await eventually { still.isShown })
    #expect(ContinuousClock.now - start >= .seconds(2))

    #expect(
      try await eventually {
        window.contentView?.layoutSubtreeIfNeeded()
        if still.isShown { try? send(.keyDown) }
        return !still.isShown
      })

    center.post(name: NSMenu.didBeginTrackingNotification, object: nil)
    #expect(try await eventually { still.menuIsOpen })
    center.post(name: NSMenu.didEndTrackingNotification, object: nil)
    #expect(try await eventually { !still.menuIsOpen })
  }

  /// Paused music opens nothing.
  @Test func nowPlayingFollowsThePause() async throws {
    let short = NowPlaying(settings: try folder.settings(), inFront: .milliseconds(20), behind: .milliseconds(20))
    try await say(.live(live: .sample(state: .paused)))
    show(PlayingFollower(), nowPlaying: short)
    #expect(try await eventually { short.hasSong })
    // One that may open waited longer than it did.
    let free = NowPlaying(settings: try folder.settings(), inFront: .milliseconds(100))
    free.window = window
    free.follow(hasSong: true)
    free.follow(plays: true)
    #expect(try await eventually { free.isShown })
    #expect(!short.isShown)
    try await say(.live(live: playing()))
    #expect(try await eventually { short.isShown })
  }

  @Test func theButtonsAskForWhatTheyShow() async throws {
    try await say(.live(live: playing()))
    show(PlayerCapsule())
    try click(previous, middle)
    #expect(try await eventually { asked.all == ["\(Press.previous)"] })
    try click(previous + 34, middle)
    #expect(try await eventually { asked.all.count == 2 })
    try click(previous + 68, middle)
    #expect(try await eventually { asked.all == [Press.previous, .pause, .next].map { "\($0)" } })
    try click(previous - 31, middle)
    #expect(try await eventually { asked.all.last == "\(Press.shuffle(on: true))" })
    try click(previous + 68 + 31, middle)
    #expect(try await eventually { asked.all.last == "\(Press.repeat(mode: .all))" })
  }

  private struct Bar: View {
    let moves: Notes
    @Environment(Music.self) private var music
    @State private var drag: SeekDrag?

    var body: some View {
      if let now = music.now { SeekBar(entry: now.entry, drag: $drag).onChange(of: drag?.part) { moves.note("moved") } }
    }
  }

  private let moves = Notes()

  private func drag() throws {
    try mouse(.leftMouseDown, 200, 10)
    for x in stride(from: CGFloat(210), through: 300, by: 10) { try mouse(.leftMouseDragged, x, 10) }
  }

  /// REQ-CON-03: one press for a whole drag.
  @Test func aDragSeeksOnce() async throws {
    try await say(.live(live: playing()))
    show(Bar(moves: moves))
    try drag()
    #expect(asked.all.isEmpty)
    try mouse(.leftMouseUp, 300, 10)
    #expect(try await eventually { !asked.all.isEmpty })
    #expect(asked.all == ["\(Press.seek(positionMs: 100_000))"])
  }

  /// §7.7: over, it shows the first song, and Segno would seek in the last one.
  @Test func aQueueThatIsOverHasNoDrag() async throws {
    var live = Live.sample(state: .stopped)
    live.queue?.finished = true
    live.canGoBack = false
    try await say(.songs(songs: ["s1", "s2", "s3"].map { .sample($0) }, missing: []), .live(live: live))
    #expect(music.now?.entry.songID == "s1" && music.position.place.durationMs > 0)
    show(Bar(moves: moves))
    try drag()
    try mouse(.leftMouseUp, 300, 10)
    try await say(.live(live: live))
    #expect(moves.all.isEmpty)
    // The bar listens again, and only to this drag.
    try await say(.live(live: playing()))
    try drag()
    try mouse(.leftMouseUp, 300, 10)
    #expect(try await eventually { !asked.all.isEmpty })
    #expect(asked.all == ["\(Press.seek(positionMs: 100_000))"])
  }

  /// The slider is there only while the volume is unfolded.
  private var isUnfolded: Bool {
    func holds(_ view: NSView) -> Bool { view is NSSlider || view.subviews.contains(where: holds) }
    return window?.contentView.map(holds) == true
  }

  @Test func theVolumeFoldsByItself() async throws {
    try await say(.live(live: playing()))
    show(PlayerCapsule())
    #expect(!isUnfolded)
    try click(volume, middle)
    #expect(try await eventually { isUnfolded && waits.all.contains(PlayerCapsule.foldsAfter) })
    waits.pass(PlayerCapsule.foldsAfter)
    #expect(try await eventually { !isUnfolded })
  }

  private func dislike(_ album: String, name: String, next: String) async throws {
    var live = playing("liked")
    live.queue?.items = ["s1", "s2", "s3", album]
    live.queue?.albumIds = ["al1", album, album, "rest"]
    live.queue?.now?.albumId = album
    live.queue?.now?.albumName = name
    try await say(.live(live: live))
    music.dislikeAlbum()
    try await say(.notice(notice: .disliked(albumId: album)))
    live.queue?.items = [next]
    live.queue?.albumIds = [next]
    try await say(.live(live: live), .pressed(id: PressID(core.presses.withLock(\.count)), outcome: .done))
    try #require(music.player.disliked?.albumID == album)
  }

  /// REQ-QUE-07: Edit > Undo works after the message is gone, also for the one before.
  @Test func undoOutlastsTheMessage() async throws {
    core.library.withLock { $0.stations = [] }
    show(PlayerNotices())
    let undoManager = try #require(window?.undoManager)
    undoManager.groupsByEvent = false
    for (album, name) in [("alA", "Hydra"), ("alB", "Silverthorn")] {
      undoManager.beginUndoGrouping()
      try await dislike(album, name: name, next: "n\(album)")
      #expect(
        try await eventually { waits.all.contains(Music.readingTime) && undoManager.undoActionName == "Dislike" })
      undoManager.endUndoGrouping()
      waits.pass(Music.readingTime)
      #expect(try await eventually { music.player.disliked == nil })
    }
    undoManager.undo()
    #expect(try await eventually { asked.all.last == "undo alB on liked" })
    undoManager.undo()
    #expect(try await eventually { asked.all.last == "undo alA on liked" })
    #expect(!undoManager.canUndo)
  }

  /// The message's own Undo takes it out of the menu too.
  @Test func theButtonUndoesOnce() async throws {
    show(PlayerNotices())
    let undoManager = try #require(window?.undoManager)
    try await dislike("alA", name: "Hydra", next: "n")
    #expect(try await eventually { undoManager.canUndo })
    var x: CGFloat = 300
    #expect(
      try await eventually {
        // The button is at the message's right end, wherever that is.
        x = x < 460 ? x + 20 : 300
        try? click(x, CapsuleLayout.noticeBottom + 16)
        return asked.all.contains("undo alA on liked")
      })
    #expect(!undoManager.canUndo && music.player.disliked == nil)
    #expect(asked.all.filter { $0.hasPrefix("undo") }.count == 1)
  }
}
