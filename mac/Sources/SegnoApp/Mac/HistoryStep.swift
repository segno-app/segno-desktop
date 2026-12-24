import AppKit

/// ‹ or › by a swipe or a mouse's side buttons, as in Safari and Finder.
enum HistoryStep: Equatable {
  case back, forward

  init?(type: NSEvent.EventType, buttonNumber: Int, swipeDeltaX: CGFloat) {
    switch type {
    case .otherMouseDown where buttonNumber == 3: self = .back
    case .otherMouseDown where buttonNumber == 4: self = .forward
    case .swipe where swipeDeltaX > 0: self = .back
    case .swipe where swipeDeltaX < 0: self = .forward
    default: return nil
    }
  }

  /// An event monitor, because SwiftUI has no command for either.
  @MainActor
  static func watch(_ navigation: LibraryNavigation) -> Any? {
    NSEvent.addLocalMonitorForEvents(matching: [.swipe, .otherMouseDown]) { event in
      guard event.window?.isMainWindow == true,
        let step = HistoryStep(
          type: event.type, buttonNumber: event.type == .otherMouseDown ? event.buttonNumber : 0,
          swipeDeltaX: event.type == .swipe ? event.deltaX : 0)
      else { return event }
      return (step == .back ? navigation.back() : navigation.forward()) ? nil : event
    }
  }
}
