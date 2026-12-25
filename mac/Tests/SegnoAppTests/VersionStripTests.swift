import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

@MainActor
struct VersionStripTests {
  /// REQ-SES-09. The window never comes on the screen.
  @Test("the message moves the page down, and the window keeps its size")
  func pageMovesDown() async throws {
    var heard: (any Listener)?
    let music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      start: { listener in
        heard = listener
        return FakeCore { _ in }
      }, signedOut: { _ in })
    let listener = try #require(heard)
    let model = AppModel(names: Names(bundle: nil), settings: try TestFolder().settings())
    let host = NSHostingView(
      rootView: LibraryView(
        music: music, navigation: model.navigation, search: model.search, queueColumn: model.queueColumn,
        nowPlaying: model.nowPlaying))
    let size = NSSize(width: 1_000, height: 640)
    let window = NSWindow(
      contentRect: CGRect(origin: .zero, size: size), styleMask: [.resizable], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    window.setContentSize(size)
    defer { window.close() }

    /// Of the page, which is the first list.
    func top(in view: NSView) -> CGFloat? {
      (view as? NSScrollView)?.contentInsets.top ?? view.subviews.lazy.compactMap(top).first
    }
    func topNow() -> CGFloat? {
      host.layoutSubtreeIfNeeded()
      return top(in: host)
    }
    try #require(try await eventually { topNow() != nil })
    let before = try #require(topNow())
    listener.update(update: .versions(versions: .serverTooOld))
    // One line.
    #expect(try await eventually { topNow().map { $0 > before + 15 && $0 < before + 40 } == true })
    #expect(host.frame.size == size && host.fittingSize.height < size.height)
    listener.update(update: .versions(versions: .fit))
    #expect(try await eventually { topNow() == before })
    #expect(host.frame.size == size)
  }
}
