import SwiftUI

extension View {
  /// A click below the rows of a list clears its selection, as in the Finder. A list in the sidebar style keeps it, and
  /// SwiftUI does not tell of the click. Everything else that such a click does stays as it is.
  func clearsOnEmptyClick(hasEndRow: Bool = false, _ clear: @escaping @MainActor () -> Void) -> some View {
    background(EmptyClickWatch(hasEndRow: hasEndRow, clear: clear))
  }
}

enum EmptyClick {
  /// `row` is the one under the pointer, below 0 for none. With an end row the last one is only room. ⌘, ⇧ and ⌃ add to a
  /// selection or open the menu.
  static func clears(row: Int, of rows: Int, hasEndRow: Bool, modifiers: NSEvent.ModifierFlags) -> Bool {
    (row < 0 || hasEndRow && row == rows - 1) && modifiers.isDisjoint(with: [.command, .shift, .control])
  }
}

private struct EmptyClickWatch: NSViewRepresentable {
  let hasEndRow: Bool
  let clear: @MainActor () -> Void

  func makeNSView(context: Context) -> WatchView { WatchView() }

  func updateNSView(_ view: WatchView, context: Context) {
    (view.hasEndRow, view.clear) = (hasEndRow, clear)
  }

  static func dismantleNSView(_ view: WatchView, coordinator: ()) { view.watch(false) }

  final class WatchView: NSView {
    fileprivate var hasEndRow = false
    fileprivate var clear: @MainActor () -> Void = {}
    private var monitor: Any?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
      super.viewDidMoveToWindow()
      watch(window != nil)
    }

    fileprivate func watch(_ on: Bool) {
      monitor.map(NSEvent.removeMonitor)
      monitor =
        on
        ? NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] event in
          self?.clicked(event)
          return event
        } : nil
    }

    private func clicked(_ event: NSEvent) {
      guard let window, event.window === window, !isHiddenOrHasHiddenAncestor,
        bounds.contains(convert(event.locationInWindow, from: nil)), let table = table(under: event, in: window)
      else { return }
      let row = table.row(at: table.convert(event.locationInWindow, from: nil))
      if EmptyClick.clears(row: row, of: table.numberOfRows, hasEndRow: hasEndRow, modifiers: event.modifierFlags) {
        clear()
      }
    }

    /// Also for the room below the last row, but not for a scroll bar.
    private func table(under event: NSEvent, in window: NSWindow) -> NSTableView? {
      let content = window.contentView
      var view = content?.hitTest(content?.convert(event.locationInWindow, from: nil) ?? .zero)
      while let shown = view {
        if let table = shown as? NSTableView { return table }
        if let clip = shown as? NSClipView { return clip.documentView as? NSTableView }
        if shown is NSScroller { return nil }
        view = shown.superview
      }
      return nil
    }
  }
}
