import SwiftUI

/// Events of the app before their views get them, as long as this is there. SwiftUI has no handlers for what a window gets
/// as a whole, nor for a scroll wheel. `takes` says whether an event ends here; the window is the one this is in.
struct EventWatch: NSViewRepresentable {
  let kinds: NSEvent.EventTypeMask
  let takes: (NSEvent, NSWindow) -> Bool

  func makeNSView(context: Context) -> NSView {
    let view = NSView()
    context.coordinator.takes = takes
    context.coordinator.monitor = NSEvent.addLocalMonitorForEvents(matching: kinds) {
      [weak view, coordinator = context.coordinator] event in
      guard let window = view?.window else { return event }
      return coordinator.takes(event, window) ? nil : event
    }
    return view
  }

  func updateNSView(_ view: NSView, context: Context) { context.coordinator.takes = takes }

  func makeCoordinator() -> Coordinator { Coordinator() }

  static func dismantleNSView(_ view: NSView, coordinator: Coordinator) {
    coordinator.monitor.map(NSEvent.removeMonitor)
  }

  @MainActor
  final class Coordinator {
    fileprivate var monitor: Any?
    fileprivate var takes: (NSEvent, NSWindow) -> Bool = { _, _ in false }
  }
}

/// Any click, key or scroll of the user in the window, or in a popover, a sheet or an alert over it.
struct InputWatch: View {
  let touched: () -> Void

  var body: some View {
    EventWatch(kinds: [
      .leftMouseDown, .rightMouseDown, .otherMouseDown, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged,
      .scrollWheel, .keyDown, .swipe, .magnify, .rotate,
    ]) { event, window in
      if (event.window ?? NSApp.keyWindow)?.isOver(window) == true { touched() }
      return false
    }
  }
}

extension NSWindow {
  /// It is this window, or opened from it, however many are in between.
  func isOver(_ window: NSWindow) -> Bool {
    self === window || (sheetParent ?? parent)?.isOver(window) == true
  }
}

extension View {
  /// The scroll wheel changes this Mac's volume while the pointer is over this view.
  func scrollsVolume() -> some View { modifier(ScrollsVolume()) }
}

enum VolumeScroll {
  /// Up is louder, whichever way the user has the wheel. A notch is a twentieth, a point of a trackpad a two hundredth.
  static func volume(from volume: Double, by delta: Double, isPrecise: Bool, isInverted: Bool) -> Double {
    min(1, max(0, volume + (isInverted ? -delta : delta) * (isPrecise ? 0.005 : 0.05)))
  }
}

private struct ScrollsVolume: ViewModifier {
  @Environment(Music.self) private var music
  @State private var isHovered = false

  func body(content: Content) -> some View {
    content
      .onHover { isHovered = $0 }
      // Taken away under the pointer it gets no exit.
      .onDisappear { isHovered = false }
      .background {
        if isHovered {
          EventWatch(kinds: .scrollWheel) { event, window in
            guard event.scrollingDeltaY != 0, window.takesEvent(event) else { return false }
            music.setVolume(
              VolumeScroll.volume(
                from: music.player.volume, by: event.scrollingDeltaY, isPrecise: event.hasPreciseScrollingDeltas,
                isInverted: event.isDirectionInvertedFromDevice))
            return true
          }
          .frame(width: 0, height: 0)
        }
      }
  }
}
