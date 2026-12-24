import Network

/// Calls when the network returns or becomes another one: the connection may be dead without anyone having noticed
/// (REQ-SES-06).
@MainActor
final class NetworkWatch {
  private let monitor = NWPathMonitor()

  init(returned: @escaping @MainActor () -> Void) {
    var change = NetworkChange()
    monitor.pathUpdateHandler = { path in
      let now = path.status == .satisfied ? "\(path.availableInterfaces) \(path.gateways)" : nil
      MainActor.assumeIsolated {
        guard change.isReturn(now) else { return }
        Log.note("the network is back, or another one")
        returned()
      }
    }
    monitor.start(queue: .main)
  }
}

struct NetworkChange {
  /// Nil until the first call, `.some(nil)` without a network.
  private var last: String??

  /// `network` says which one is there, nil for none. macOS also calls when nothing here has changed, and once at first.
  mutating func isReturn(_ network: String?) -> Bool {
    defer { last = .some(network) }
    guard let last, let network else { return false }
    return last != network
  }
}
