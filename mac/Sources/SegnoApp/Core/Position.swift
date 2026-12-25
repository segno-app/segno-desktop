import Observation
import SegnoClient

/// A song at its place in the queue. The same song twice is two entries.
struct QueueEntry: Hashable {
  let queueID: String
  /// Nil when it plays here and is not in the list that is shown (REQ-CON-01).
  let index: Int?
  let songID: String
}

/// For a time that has to pass. A test brings its own.
typealias Wait = @Sendable (Duration) async throws -> Void
let realWait: Wait = { try await Task.sleep(for: $0) }

/// Where the song is. The core says it when something changes, and in between its clock does (REQ-CON-02).
@MainActor @Observable
final class Position {
  private static let nowhere = Place(positionMs: 0, at: 0, running: false, durationMs: 0)

  /// From this place on it runs by itself. It changes with a pause, a seek or another song, never by the second.
  private(set) var place = nowhere
  /// What the time shows. It moves on while the song runs and the window can be seen.
  private(set) var seconds: UInt64 = 0
  /// Grows when a clock that ran by itself may be wrong: after a sleep, or when the window is seen again.
  private(set) var looks = 0

  @ObservationIgnored private var isSeen = false
  @ObservationIgnored private var running: Task<Void, Never>?
  @ObservationIgnored private let clock: () -> UInt64

  /// `clock` is the core's, in milliseconds. It goes on while the Mac sleeps.
  init(clock: @escaping () -> UInt64) {
    self.clock = clock
  }

  isolated deinit { running?.cancel() }

  var ms: UInt64 { place.ms(at: clock()) }
  /// The seconds tick now.
  var ticks: Bool { running != nil }

  func take(_ place: Place) {
    if place != self.place { self.place = place }
    run()
  }

  /// A seek that was just pressed. The core says the same a moment later, and the song must not jump back for a frame.
  func ask(_ positionMs: UInt64) {
    take(Place(positionMs: positionMs, at: clock(), running: place.running, durationMs: place.durationMs))
  }

  /// While nobody can see it, it does nothing.
  func seen(_ isSeen: Bool) {
    guard isSeen != self.isSeen else { return }
    self.isSeen = isSeen
    look()
  }

  /// Also after a sleep, when the core has nothing new to say yet.
  func look() {
    looks += 1
    run()
  }

  private func run() {
    running?.cancel()
    running = nil
    guard tell() != nil, isSeen else { return }
    running = Task { [weak self] in
      while let wait = self?.tell() {
        do { try await Task.sleep(for: .milliseconds(wait), tolerance: .milliseconds(20)) } catch { return }
      }
      if !Task.isCancelled { self?.running = nil }
    }
  }

  /// Nil when the song stands. Else the milliseconds to its next second.
  private func tell() -> UInt64? {
    let ms = ms
    if ms / 1_000 != seconds { seconds = ms / 1_000 }
    guard place.running, place.durationMs == 0 || ms < place.durationMs else { return nil }
    return 1_000 - ms % 1_000
  }
}

extension Place {
  func ms(at now: UInt64) -> UInt64 {
    let ms = positionMs + (running && now > at ? now - at : 0)
    return durationMs == 0 ? ms : min(ms, durationMs)
  }
}

/// A drag of the seek bar. One that outlasts its song says nothing about the next one.
struct SeekDrag: Equatable {
  let entry: QueueEntry
  /// Of the song's length.
  var part: Double

  func ms(of durationMs: UInt64) -> UInt64 { UInt64(part * Double(durationMs)) }
}
