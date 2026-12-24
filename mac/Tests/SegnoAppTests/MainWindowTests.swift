import AppKit
import SwiftUI
import Testing

@testable import SegnoApp

/// REQ-MAC-06, REQ-DSK-02: what happens without the window. No window comes on the screen here.
@MainActor
final class MainWindowTests {
  /// Notes what is asked of it.
  private final class Window: NSWindow {
    var seen = true
    var inDock = false
    var asked: [String] = []
    override var isVisible: Bool { seen }
    override var isMiniaturized: Bool { inDock }
    override func deminiaturize(_ sender: Any?) { asked.append("out of the Dock") }
    override func makeKeyAndOrderFront(_ sender: Any?) { asked.append("front") }
  }

  private let main = MainWindow()
  private let window = Window(contentRect: .zero, styleMask: .titled, backing: .buffered, defer: true)
  private var opened = 0

  init() {
    window.isReleasedWhenClosed = false
    main.open = { [unowned self] in opened += 1 }
  }

  private func tell(_ name: Notification.Name) { NotificationCenter.default.post(name: name, object: window) }

  @Test func aClosedWindowIsMadeAgain() {
    #expect(!main.isOpen)
    main.found(window)
    #expect(main.isOpen)
    main.show()
    #expect(window.asked == ["front"] && opened == 0)
    tell(NSWindow.willCloseNotification)
    #expect(!main.isOpen)
    main.show()
    #expect(window.asked == ["front"] && opened == 1)
    // The same one again.
    tell(NSWindow.didBecomeKeyNotification)
    #expect(main.isOpen)
    // A new one has come, and only now the old one closes.
    let next = Window(contentRect: .zero, styleMask: .titled, backing: .buffered, defer: true)
    next.isReleasedWhenClosed = false
    main.found(next)
    tell(NSWindow.willCloseNotification)
    #expect(main.isOpen)
  }

  /// macOS brings back a window only when it sees none, and About is one.
  @Test func aClickInTheDockBringsItBackBesideAbout() {
    main.found(window)
    #expect(main.reopens(hasVisibleWindows: true) && window.asked.isEmpty)
    (window.seen, window.inDock) = (false, true)
    #expect(main.reopens(hasVisibleWindows: false) && window.asked.isEmpty)
    #expect(!main.reopens(hasVisibleWindows: true) && window.asked == ["out of the Dock", "front"])
    tell(NSWindow.willCloseNotification)
    #expect(main.reopens(hasVisibleWindows: false) && opened == 0)
    #expect(!main.reopens(hasVisibleWindows: true) && opened == 1)
  }

  /// The window never comes on the screen.
  @Test func theContentTellsOfItsWindow() async throws {
    let model = AppModel(names: Names(bundle: nil), settings: try TestFolder().settings())
    let host = NSHostingView(rootView: RootView(model: model))
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    #expect(try await eventually { model.window.isOpen && model.window.open != nil })
    model.window.show()
    #expect(window.asked == ["front"])
  }

  /// REQ-MAC-06, and the way that the Dock's click takes.
  @Test func theAppOutlivesItsWindow() throws {
    let model = AppModel(names: Names(bundle: nil), settings: try TestFolder().settings())
    let app = AppDelegate(model)
    #expect(!app.applicationShouldTerminateAfterLastWindowClosed(.shared))
    model.window.open = { [unowned self] in opened += 1 }
    #expect(!app.applicationShouldHandleReopen(.shared, hasVisibleWindows: true) && opened == 1)
  }
}
