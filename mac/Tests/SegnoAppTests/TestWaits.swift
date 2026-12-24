import Synchronization

/// Waits that end only when the test says so.
final class TestWaits: Sendable {
  private struct Waiting {
    let id: Int
    let duration: Duration
    let end: CheckedContinuation<Void, any Error>
  }

  private struct State {
    var next = 0
    var waiting: [Waiting] = []
    /// Cancelled before they waited.
    var gone: Set<Int> = []
  }

  private let state = Mutex(State())

  var all: [Duration] { state.withLock { $0.waiting.map(\.duration) } }

  @Sendable func wait(_ duration: Duration) async throws {
    let id = state.withLock { state in
      state.next += 1
      return state.next
    }
    try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { end in
        let isGone = state.withLock { state in
          if state.gone.remove(id) != nil { return true }
          state.waiting.append(Waiting(id: id, duration: duration, end: end))
          return false
        }
        if isGone { end.resume(throwing: CancellationError()) }
      }
    } onCancel: {
      let waiting = state.withLock { state -> Waiting? in
        guard let index = state.waiting.firstIndex(where: { $0.id == id }) else {
          state.gone.insert(id)
          return nil
        }
        return state.waiting.remove(at: index)
      }
      waiting?.end.resume(throwing: CancellationError())
    }
  }

  /// All that wait for so long are through.
  func pass(_ duration: Duration) {
    let through = state.withLock { state in
      let through = state.waiting.filter { $0.duration == duration }
      state.waiting.removeAll { $0.duration == duration }
      return through
    }
    for waiting in through { waiting.end.resume() }
  }
}
