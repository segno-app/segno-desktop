import Foundation
import Network
import dnssd

/// The first time an app reaches for a computer in the local network, macOS refuses at once and asks the user meanwhile.
/// Only a connection of Apple's Network framework says so, and it goes on by itself once the user allows it (Apple's
/// TN3179). macOS gives an open question and a refusal the same reason.
enum LocalNetwork {
  enum Wait: Equatable {
    /// macOS keeps the app from the local network. It may be asking the user right now.
    case denied
    /// The name is still looked up. macOS may be asking, or no computer has it.
    case lookup
  }

  /// With the number of the connection that says it.
  private enum News {
    case found([String])
    case denied(Int)
    case nameDenied, notYet, reached, unknownName, late
    case pathIsGood(Int)
    case other(Int)
  }

  /// Whether it is worth trying again, now that the user has allowed it. `waits` is called when that takes longer; the wait
  /// ends with the task at the latest. False when something else is in the way.
  static func opens(to address: String, waits: @escaping @MainActor @Sendable (Wait) -> Void) async -> Bool {
    guard let url = URL(string: address), let host = url.host(percentEncoded: false),
      let port = NWEndpoint.Port(rawValue: UInt16(clamping: url.port ?? (url.scheme == "https" ? 443 : 80)))
    else { return false }
    // Such a name is not looked up before the user has answered, and only a connection to the name says that. With every
    // other name, only a connection to the number says that macOS is in the way.
    let isLocalName = [".local", ".local."].contains { host.lowercased().hasSuffix($0) }
    let (news, hear) = AsyncStream.makeStream(of: News.self)
    if isLocalName { hear.yield(.found([host])) } else { lookUp(host) { hear.yield(.found($0)) } }
    // In one queue, so that a path that was good at first is not heard after the refusal.
    let queue = DispatchQueue(label: "local network", qos: .userInitiated)
    var connections: [NWConnection] = []
    defer { for connection in connections { connection.cancel() } }
    // macOS says it at once. A computer that is off, or a lookup without an answer, says nothing for long.
    let limit = Task {
      try await Task.sleep(for: .seconds(2))
      hear.yield(.late)
    }
    defer { limit.cancel() }
    var wait: Wait?
    var denied: Set<Int> = []
    var others: Set<Int> = []
    for await event in news {
      switch event {
      case .found(let hosts):
        guard !hosts.isEmpty else { return false }
        connections = hosts.enumerated().map { number, host in
          connection(number, to: .hostPort(host: NWEndpoint.Host(host), port: port)) { hear.yield($0) }
        }
        for connection in connections { connection.start(queue: queue) }
      case .denied(let number):
        denied.insert(number)
        if wait != .denied { await waits(.denied) }
        wait = .denied
      case .nameDenied:
        if wait != .denied { await waits(.denied) }
        wait = .denied
      case .pathIsGood(let number): if denied.contains(number) { return true }
      case .reached: return true
      // Right after "Allow" a name is found, but for a moment its computer cannot be reached. The connection goes on.
      case .notYet: break
      case .unknownName: if wait == .lookup { return false }
      case .other(let number):
        // After a wait the sign-in itself finds out what is wrong now.
        if denied.contains(number) || isLocalName && wait != nil { return true }
        others.insert(number)
        if others.count == connections.count { return false }
      case .late where wait != nil: break
      case .late:
        guard isLocalName else { return false }
        wait = .lookup
        await waits(.lookup)
        // The connection looks for a name for ever. The system's own lookup waits only while macOS asks the user, and
        // then gives up after some seconds.
        lookUp(host) { numbers in
          guard numbers.isEmpty else { return }
          // After a refusal it gives up at once, and the connection says why.
          Thread.sleep(forTimeInterval: 1)
          hear.yield(.unknownName)
        }
      }
    }
    return false
  }

  private static func connection(
    _ number: Int, to endpoint: NWEndpoint, says: @escaping @Sendable (News) -> Void
  ) -> NWConnection {
    let connection = NWConnection(to: endpoint, using: .tcp)
    connection.stateUpdateHandler = { [weak connection] state in
      switch state {
      case .waiting(.dns(DNSServiceErrorType(kDNSServiceErr_PolicyDenied))): says(.nameDenied)
      case .waiting where connection?.currentPath?.unsatisfiedReason == .localNetworkDenied: says(.denied(number))
      case .waiting(.posix(.ENETDOWN)): says(.notYet)
      case .ready: says(.reached)
      case .waiting, .failed, .cancelled: says(.other(number))
      default: break
      }
    }
    connection.pathUpdateHandler = { path in
      if path.status == .satisfied { says(.pathIsGood(number)) }
    }
    return connection
  }

  /// The addresses that a name leads to: none when nobody knows it. It may take as long as the user takes to answer, or
  /// as the system waits for the network, so it has a thread of its own and nobody waits for it.
  private static func lookUp(_ host: String, found: @escaping @Sendable (_ numbers: [String]) -> Void) {
    Thread.detachNewThread {
      var hints = addrinfo()
      hints.ai_socktype = SOCK_STREAM
      var first: UnsafeMutablePointer<addrinfo>?
      guard getaddrinfo(host, nil, &hints, &first) == 0 else { return found([]) }
      defer { freeaddrinfo(first) }
      found(
        sequence(first: first, next: { $0?.pointee.ai_next }).compactMap { address in
          guard let info = address?.pointee else { return nil }
          var name = [CChar](repeating: 0, count: Int(NI_MAXHOST))
          let failed = getnameinfo(info.ai_addr, info.ai_addrlen, &name, socklen_t(name.count), nil, 0, NI_NUMERICHOST)
          return failed == 0
            ? String(decoding: name.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self) : nil
        })
    }
  }
}
