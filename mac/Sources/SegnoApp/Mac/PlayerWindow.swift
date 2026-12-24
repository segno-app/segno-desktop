import SwiftUI

/// Whether the user can see the window at all: not while it is covered, closed or in the Dock. SwiftUI does not say it.
struct WindowSight: NSViewRepresentable {
  let seen: (Bool) -> Void

  func makeNSView(context: Context) -> SightView {
    let view = SightView()
    view.seen = seen
    return view
  }

  func updateNSView(_ view: SightView, context: Context) {}

  static func dismantleNSView(_ view: SightView, coordinator: ()) {
    view.watch(nil)
  }

  final class SightView: NSView {
    fileprivate var seen: (Bool) -> Void = { _ in }
    private var watching: (any NSObjectProtocol)?

    override func viewDidMoveToWindow() {
      super.viewDidMoveToWindow()
      watch(window)
    }

    fileprivate func watch(_ window: NSWindow?) {
      watching.map(NotificationCenter.default.removeObserver)
      watching = window.map { window in
        NotificationCenter.default.addObserver(
          forName: NSWindow.didChangeOcclusionStateNotification, object: window, queue: .main
        ) { [weak self] _ in
          MainActor.assumeIsolated { self?.tell() }
        }
      }
      tell()
    }

    private func tell() { seen(window?.occlusionState.contains(.visible) == true) }
  }
}

/// The window that a view is in, and nil when it has left it.
struct WindowFinder: NSViewRepresentable {
  let found: (NSWindow?) -> Void

  func makeNSView(context: Context) -> NSView { Finder(found) }

  func updateNSView(_ view: NSView, context: Context) {}

  private final class Finder: NSView {
    private let found: (NSWindow?) -> Void

    init(_ found: @escaping (NSWindow?) -> Void) {
      self.found = found
      super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidMoveToWindow() {
      super.viewDidMoveToWindow()
      found(window)
    }
  }
}

/// The Esc key, as long as this is there. The capsule never has the keyboard, so SwiftUI's own key handlers would not get
/// it.
struct EscapeWatch: View {
  let pressed: () -> Void

  var body: some View {
    EventWatch(kinds: .keyDown) { event, window in
      guard event.keyCode == 53, event.modifierFlags.isDisjoint(with: [.command, .option, .control, .shift]),
        window.isKeyWindow, window.takesEvent(event), !(window.firstResponder is NSTextView)
      else { return false }
      pressed()
      return true
    }
  }
}

extension NSWindow {
  /// An event of a popover, a sheet or an alert is theirs.
  func takesEvent(_ event: NSEvent) -> Bool {
    event.window === self && !hasPopover && attachedSheet == nil
  }

  /// In full screen the toolbar has a window of its own over this one, and is no popover, but may have one.
  var hasPopover: Bool {
    let toolbar = standardWindowButton(.closeButton)?.window
    return childWindows?.contains { child in
      child === toolbar ? child.childWindows?.contains(where: \.isVisible) == true : child.isVisible
    } == true
  }
}

/// Keys that a menu gets before a text field does. While text is edited they are the text's, and SwiftUI does not tell a
/// command about that.
@MainActor
enum TextKeys {
  /// The text that is edited now.
  static var editing: NSTextView? { NSApp?.keyWindow?.firstResponder as? NSTextView }

  /// Writes a space. False when there is no text to write in.
  static func space(in text: NSTextView?) -> Bool {
    guard let text, text.isEditable else { return false }
    text.insertText(" ", replacementRange: text.selectedRange())
    return true
  }
}

extension Music {
  /// The Space key: a space in text that is edited, else Play or Pause.
  func space(in text: NSTextView?) {
    if !TextKeys.space(in: text) { playOrPause() }
  }
}

extension View {
  /// Space plays or pauses also where a list has the keyboard. A list would keep it to select by typing, so it is handed to
  /// the menu, which decides as for any other Space.
  func passesSpaceOn() -> some View {
    onKeyPress(.space, phases: .down) { _ in
      guard let event = NSApp.currentEvent, event.type == .keyDown,
        NSApp.mainMenu?.performKeyEquivalent(with: event) == true
      else { return .ignored }
      return .handled
    }
  }
}
