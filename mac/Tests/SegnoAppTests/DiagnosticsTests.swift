import AppKit
import SegnoClient
import Testing

@testable import SegnoApp

/// REQ-MAC-08
@MainActor
struct DiagnosticsTests {
  private let folder = TestFolder()
  private let info = ["CFBundleVersion": "345", "AppCoreVersion": "0.1.10"]

  private func signedIn() async throws -> AppModel {
    let segno = Segno(
      signIn: { address, _, _ in
        Session(
          address: address, token: "secret-token", serverId: "s-id", serverName: "Living Room", userId: "u-id",
          userName: "alice", deviceId: "d-id")
      }, signOut: { _, _ in true },
      start: { _, _, ear in
        ear.update(update: .connection(connection: .online))
        var live = Live.sample(state: .playing, holder: "d-id")
        live.here = Here(
          index: 1, songId: "s2", place: Place(positionMs: 0, at: 0, running: true, durationMs: 0), playing: true,
          gain: Gain(db: -9.114, source: .album))
        ear.update(update: .live(live: live))
        return FakeCore { _ in }
      })
    let model = AppModel(
      names: Names(bundle: "Segno Dev"), settings: try folder.settings(), segno: segno,
      tokens: Tokens(read: { _ in nil }, write: { _, _ in }, keepOnly: { _ in }))
    await model.signIn(server: "http://localhost:7440", user: "alice", password: "p")
    try #require(try await eventually { model.music?.live != nil && model.music?.software != nil })
    return model
  }

  @Test func aboutSaysWhatIsAskedFor() async throws {
    let about = Diagnostics(try await signedIn(), info: info, engine: "0.40.0").about.map { "\($0.label): \($0.value)" }
    #expect(
      about == [
        "Server: localhost:7440", "Segno: 0.41.0", "Connection: Connected", "Shared Core: 0.1.10",
        "Player Engine: mpv 0.40.0", "Loudness: Album · −9.11 dB",
      ])
  }

  @Test func theReportNamesNobody() async throws {
    let report = Diagnostics(try await signedIn(), info: info, engine: "0.40.0").report
    for part in ["(345)", "0.1.10", "mpv 0.40.0", "Segno: 0.41.0", "Connected", "−9.11 dB", "macOS"] {
      #expect(report.contains(part))
    }
    for part in ["localhost", "7440", "alice", "Living Room", "secret", "s-id", "u-id", "d-id"] {
      #expect(!report.contains(part))
    }
  }

  @Test func theReportIsWhatIsCopied() async throws {
    let diagnostics = Diagnostics(try await signedIn(), info: info, engine: "0.40.0")
    let pasteboard = NSPasteboard.withUniqueName()
    defer { pasteboard.releaseGlobally() }
    diagnostics.copy(to: pasteboard)
    #expect(pasteboard.string(forType: .string) == diagnostics.report)
  }

  @Test func theGainNamesItsSource() {
    let said = [GainSource.album, .song, .none].map { Words.of(Gain(db: 1.5, source: $0)) }
    #expect(said == ["Album · +1.50 dB", "Song · +1.50 dB", "None · +1.50 dB"])
  }

  /// The bundled libmpv says it itself.
  @Test func theEngineHasAVersion() throws {
    let version = try #require(Diagnostics.engineVersion)
    #expect(version.first?.isNumber == true && version.contains("."))
  }

  @Test func signedOutIsSaidToo() throws {
    let model = AppModel(
      names: Names(bundle: nil), settings: try folder.settings(),
      tokens: Tokens(read: { _ in nil }, write: { _, _ in }, keepOnly: { _ in }))
    let lines = Diagnostics(model, info: nil, engine: nil).about
    #expect(!lines.map(\.label).contains("Server") && lines.contains(.init(label: "Connection", value: "Signed out")))
    #expect(lines.contains(.init(label: "Player Engine", value: "mpv unknown")))
  }
}
