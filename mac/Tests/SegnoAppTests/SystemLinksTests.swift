import AppKit
import CoreAudio
import SegnoClient
import Synchronization
import Testing

@testable import SegnoApp

/// What this Mac and the app tell each other (REQ-DSK-06, REQ-MAC-02, REQ-MAC-05). Nothing here is the Mac's own.
@MainActor
final class SystemLinksTests {
  private struct Unreadable: Error {}

  private let asked = Notes()
  private let folder = TestFolder()
  private let mac = NotificationCenter()
  /// What CoreAudio has. Without `there` it does not answer.
  private var inUse = "pods"
  private var there: Set<String>? = ["mac", "pods"]
  private var reads = 0
  private var changed: [AudioObjectPropertySelector: () -> Void] = [:]
  private var shown: [[String: Any]?] = []
  private var keys = 0

  private var sound: OutputWatch.System {
    OutputWatch.System { [unowned self] in
      reads += 1
      guard let there else { throw Unreadable() }
      return (inUse, there)
    } listen: { [unowned self] property, act in
      changed[property] = act
    }
  }

  private var nowPlaying: MediaCenter.System {
    MediaCenter.System { [unowned self] info, _ in
      shown.append(info)
    } listen: { [unowned self] _, _ in
      keys += 1
    } enable: { _, _ in
    }
  }

  /// Signed in, with a song that plays here.
  private func playing(_ environment: [String: String] = [:]) async throws -> AppModel {
    let core = FakeCore(asked.note)
    let segno = Segno(
      signIn: { address, user, _ in
        Session(
          address: address, token: "t", serverId: "s", serverName: "", userId: "u", userName: user, deviceId: "mac")
      }, signOut: { _, _ in true },
      start: { _, _, ear in
        let place = Place(positionMs: 0, at: 0, running: true, durationMs: 200_000)
        let here = Here(index: 0, songId: "s1", place: place, playing: true, gain: nil)
        ear.update(update: .live(live: .sample(state: .playing, here: here, holder: "mac")))
        return core
      })
    let model = AppModel(
      names: Names(bundle: nil, environment: environment), settings: try folder.settings(), segno: segno,
      tokens: Tokens(read: { _ in nil }, write: { _, _ in }, keepOnly: { _ in }))
    await model.signIn(server: "http://localhost:7440", user: "alice", password: "p")
    try #require(try await eventually { model.music?.live != nil })
    return model
  }

  private func links(_ model: AppModel) -> SystemLinks {
    SystemLinks(model, workspace: mac, sound: sound, nowPlaying: nowPlaying)
  }

  /// The sleep waits until the place is with Segno.
  @Test func theSleepWaitsForSegno() async throws {
    let links = links(try await playing())
    mac.post(name: NSWorkspace.willSleepNotification, object: nil)
    #expect(asked.all.last == "sleep 2000")
    mac.post(name: NSWorkspace.didWakeNotification, object: nil)
    #expect(asked.all.last == "woke")
    withExtendedLifetime(links) {}
  }

  /// Whichever of the two CoreAudio tells of.
  @Test(arguments: [kAudioHardwarePropertyDevices, kAudioHardwarePropertyDefaultOutputDevice])
  func headphonesThatGoAwayPause(told property: AudioObjectPropertySelector) async throws {
    let links = links(try await playing())
    (inUse, there) = ("mac", ["mac"])
    let tell = try #require(changed[property])
    tell()
    #expect(asked.all.last == "\(Press.pauseHere)")
    withExtendedLifetime(links) {}
  }

  /// REQ-MAC-02: the installed app is the one that is heard.
  @Test func aSilentRunTouchesNeitherKeysNorSound() async throws {
    let links = links(try await playing(["SEGNO_APP_SILENT": "1"]))
    try await Task.sleep(for: .milliseconds(50))
    #expect(keys == 0 && shown.isEmpty && reads == 0 && changed.isEmpty)
    mac.post(name: NSWorkspace.willSleepNotification, object: nil)
    #expect(asked.all.last == "sleep 2000")
    withExtendedLifetime(links) {}
  }

  @Test func quittingEmptiesNowPlaying() async throws {
    let links = links(try await playing())
    try #require(try await eventually { shown.last.map { $0 != nil } == true })
    let lastWords = links.quit()
    #expect(shown.last.map { $0 == nil } == true)
    await Task.detached { lastWords() }.value
    #expect(asked.all.last == "quit")
  }

  /// CoreAudio that does not answer is no output that went away. It is asked once more.
  @Test func soundThatCannotBeReadPausesNothing() async throws {
    let waits = TestWaits()
    var losses = 0
    let watch = OutputWatch(sound, wait: waits.wait) { losses += 1 }
    there = nil
    let tell = try #require(changed[kAudioHardwarePropertyDevices])
    tell()
    try #require(try await eventually { waits.all == [OutputWatch.pauseBeforeRetry] })
    #expect(losses == 0)
    waits.pass(OutputWatch.pauseBeforeRetry)
    #expect(try await eventually { reads == 3 } && losses == 0)
    try await Task.sleep(for: .milliseconds(20))
    #expect(waits.all.isEmpty)

    tell()
    try #require(try await eventually { !waits.all.isEmpty })
    (inUse, there) = ("mac", ["mac"])
    waits.pass(OutputWatch.pauseBeforeRetry)
    #expect(try await eventually { losses == 1 })
    withExtendedLifetime(watch) {}
  }
}

/// REQ-SND-09: a pause when headphones go away, and only then.
struct OutputTests {
  /// Milliseconds, the output that macOS names, all that are there, and whether one in use went away.
  typealias Step = (Int, String?, Set<String>, Bool)

  @Test(
    arguments: [
      // Pulled out, whichever macOS says first.
      [(0, "pods", ["mac", "pods"], false), (5_000, "mac", ["mac"], true), (5_010, "mac", ["mac"], false)],
      [(0, "pods", ["mac", "pods"], false), (5_000, "mac", ["mac", "pods"], false), (5_200, "mac", ["mac"], true)],
      [(0, "pods", ["mac", "pods"], false), (5_000, "pods", ["mac"], true), (5_200, "mac", ["mac"], false)],
      // They come.
      [(0, "mac", ["mac"], false), (5_000, "mac", ["mac", "pods"], false), (5_100, "pods", ["mac", "pods"], false)],
      // The user picks another one, and puts the old one away later.
      [(0, "pods", ["mac", "pods"], false), (5_000, "mac", ["mac", "pods"], false), (9_000, "mac", ["mac"], false)],
      // Another one than that in use goes.
      [(0, "mac", ["mac", "screen"], false), (5_000, "mac", ["mac"], false)],
      // Twice within a moment.
      [
        (0, "pods", ["mac", "pods", "screen"], false), (5_000, "screen", ["mac", "pods", "screen"], false),
        (5_100, "mac", ["mac", "screen"], true), (5_200, "mac", ["mac"], false),
      ],
      [
        (0, "mac", ["mac"], false), (5_000, "pods", ["mac", "pods"], false), (5_100, "mac", ["mac", "pods"], false),
        (5_200, "pods", ["mac", "pods"], false), (9_000, "mac", ["mac"], true),
      ],
      // The only one.
      [(0, "pods", ["pods"], false), (5_000, nil, [], true), (6_000, "pods", ["pods"], false)],
      [(0, nil, [], false), (5_000, "pods", ["pods"], false)],
    ] as [[Step]])
  func onlyALossCounts(steps: [Step]) {
    var outputs = Outputs()
    let start = ContinuousClock.now
    let lost = steps.map { outputs.lost(inUse: $0.1, there: $0.2, at: start + .milliseconds($0.0)) }
    #expect(lost == steps.map(\.3))
  }
}
