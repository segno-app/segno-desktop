import AppKit

/// Calls before this Mac sleeps and after it woke (REQ-DSK-06). The Mac waits with its sleep until `sleeps` has returned,
/// for 30 seconds at most, so it is called while macOS announces the sleep and not later on a queue.
@MainActor
final class SleepWatch {
  private let center: NotificationCenter
  private var watches: [any NSObjectProtocol] = []

  init(
    _ center: NotificationCenter = NSWorkspace.shared.notificationCenter, sleeps: @escaping @MainActor () -> Void,
    woke: @escaping @MainActor () -> Void
  ) {
    self.center = center
    for (name, act) in [(NSWorkspace.willSleepNotification, sleeps), (NSWorkspace.didWakeNotification, woke)] {
      // AppKit posts both on the main thread.
      watches.append(center.addObserver(forName: name, object: nil, queue: nil) { _ in MainActor.assumeIsolated(act) })
    }
  }

  isolated deinit { watches.forEach(center.removeObserver) }
}
