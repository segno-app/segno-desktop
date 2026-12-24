import AppKit
import Observation

/// The one window. The app goes on without it (REQ-MAC-06), so whatever needs it asks here first.
@MainActor @Observable
final class MainWindow {
  /// Also in the Dock or covered.
  private(set) var isOpen = false
  /// SwiftUI makes a new one. `RootView` says how.
  @ObservationIgnored var open: (() -> Void)?
  @ObservationIgnored var closed: (() -> Void)?
  @ObservationIgnored private weak var window: NSWindow?
  @ObservationIgnored private var watches: [any NSObjectProtocol] = []

  isolated deinit { watches.forEach(NotificationCenter.default.removeObserver) }

  /// The content is in this window. Only the window itself says that it closes, since the content of an old one may go
  /// after a new one has come.
  func found(_ window: NSWindow) {
    isOpen = true
    guard window !== self.window else { return }
    self.window = window
    watches.forEach(NotificationCenter.default.removeObserver)
    // SwiftUI may show the same window again after it was closed.
    watches = [
      (NSWindow.willCloseNotification, false), (NSWindow.didBecomeKeyNotification, true),
      (NSWindow.didBecomeMainNotification, true),
    ].map { name, isOpen in
      NotificationCenter.default.addObserver(forName: name, object: window, queue: nil) { [weak self] _ in
        MainActor.assumeIsolated {
          self?.isOpen = isOpen
          if !isOpen { self?.closed?() }
        }
      }
    }
  }

  func show() {
    guard isOpen, let window else { return open?() ?? () }
    if window.isMiniaturized { window.deminiaturize(nil) }
    window.makeKeyAndOrderFront(nil)
  }

  /// A click in the Dock, or a second start. True when macOS and SwiftUI do it, which they only do when no window can be
  /// seen: About is one too.
  func reopens(hasVisibleWindows: Bool) -> Bool {
    guard hasVisibleWindows, !(isOpen && window?.isVisible == true) else { return true }
    show()
    return false
  }
}
