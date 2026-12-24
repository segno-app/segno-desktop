import CoreAudio

/// Calls when the sound output in use goes away: headphones that are pulled out, AirPods that disconnect (REQ-SND-09).
/// The core does not say so, and the player goes on with the next output, which may be the loudspeakers.
@MainActor
final class OutputWatch {
  /// CoreAudio. A test brings its own.
  struct System {
    /// The output that macOS names, and all that are there.
    let read: @MainActor () throws -> (inUse: String?, there: Set<String>)
    /// Calls after each change of this property.
    let listen: @MainActor (AudioObjectPropertySelector, @escaping @MainActor () -> Void) -> Void
  }

  /// After a read that failed.
  static let pauseBeforeRetry: Duration = .milliseconds(100)

  private var outputs = Outputs()
  private let system: System
  private let wait: Wait
  private let gone: @MainActor () -> Void

  init(_ system: System, wait: @escaping Wait = realWait, gone: @escaping @MainActor () -> Void) {
    (self.system, self.wait, self.gone) = (system, wait, gone)
    look()
    for property in [kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices] {
      system.listen(property) { [weak self] in self?.look() }
    }
  }

  private func look(again: Bool = true) {
    do {
      let (inUse, there) = try system.read()
      guard outputs.lost(inUse: inUse, there: there, at: .now) else { return }
      Log.note("the sound output in use went away")
      gone()
    } catch {
      // What was there before still counts.
      Log.failed("reading the sound outputs", error)
      guard again else { return }
      Task { [weak self, wait] in
        try? await wait(Self.pauseBeforeRetry)
        self?.look(again: false)
      }
    }
  }
}

extension OutputWatch.System {
  static let mac = Self {
    let system = AudioHardwareSystem.shared
    // One that goes away right now does not answer any more.
    let there = Set(try system.devices.compactMap { try? $0.uid })
    return (try system.defaultOutputDevice?.uid, there)
  } listen: { property, changed in
    var address = AudioObjectPropertyAddress(
      mSelector: property, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    let status = AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, .main) { _, _ in
      MainActor.assumeIsolated(changed)
    }
    if status != noErr { Log.note("the sound output cannot be watched: \(status)") }
  }
}

/// Tells an output that went away from one that the user changed.
struct Outputs {
  /// macOS may name the next output first, and take the old one away only then. The app may
  /// hear of that some tenths of a second late, because the player holds up CoreAudio's calls while it changes its output.
  /// Both together stay well under a second. Whoever changes
  /// the output and pulls the old one out within that second gets a pause too many, which is better than one too few.
  static let moment = Duration.seconds(1)

  private var last: String?
  /// Those that were in use until a moment ago. macOS may change its mind twice in that time.
  private var left: [(output: String, at: ContinuousClock.Instant)] = []

  /// True once for each output that went away. The names are CoreAudio's, which a device keeps when it comes back.
  mutating func lost(inUse: String?, there: Set<String>, at now: ContinuousClock.Instant) -> Bool {
    let inUse = inUse.flatMap { there.contains($0) ? $0 : nil }
    if let last, last != inUse { left.append((last, now)) }
    last = inUse
    left.removeAll { now - $0.at > Self.moment }
    guard left.contains(where: { !there.contains($0.output) }) else { return false }
    left = []
    return true
  }
}
