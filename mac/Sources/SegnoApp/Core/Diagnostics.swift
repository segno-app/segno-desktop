import AppKit
import SegnoClient

/// What About says of this app, and what is copied for a report (REQ-MAC-08).
struct Diagnostics {
  /// Of the libmpv that runs. It is asked once, because an engine is started for it.
  static let engineVersion = libmpvVersion()

  struct Line: Equatable {
    let label: String
    let value: String
  }

  let app: String
  let version: String
  let build: String
  let core: String
  let engine: String
  let host: String?
  let segno: String?
  let connection: Connection?
  let gain: Gain?

  @MainActor
  init(
    _ model: AppModel, info: [String: Any]? = Bundle.main.infoDictionary, engine: String? = Self.engineVersion
  ) {
    app = model.names.app
    version = ThisMac.version
    build = info?["CFBundleVersion"] as? String ?? "0"
    // Written into the app by scripts/build-app. The core has no call for it.
    core = info?["AppCoreVersion"] as? String ?? "unknown"
    self.engine = engine ?? "unknown"
    host = model.music?.account.host
    segno = model.music?.software?.version
    connection = model.music?.connection
    gain = model.music?.live?.here?.gain
  }

  private var common: [Line] {
    [
      Line(label: "Segno", value: segno ?? "unknown"),
      Line(label: "Connection", value: connection.map(Words.of) ?? "Signed out"),
      Line(label: "Shared Core", value: core),
      Line(label: "Player Engine", value: "mpv \(engine)"),
      Line(label: "Loudness", value: gain.map(Words.of) ?? "Nothing plays on this Mac"),
    ]
  }

  /// Beneath the name and the version, which macOS's panel shows by itself.
  var about: [Line] {
    (host.map { [Line(label: "Server", value: $0)] } ?? []) + common
  }

  @MainActor
  func copy(to pasteboard: NSPasteboard) {
    pasteboard.clearContents()
    pasteboard.setString(report, forType: .string)
  }

  /// Without an address, a name or the token.
  var report: String {
    let system = ProcessInfo.processInfo.operatingSystemVersionString
    let lines = [Line(label: app, value: "\(version) (\(build))"), Line(label: "macOS", value: system)]
    return (lines + common).map { "\($0.label): \($0.value)" }
      .joined(separator: "\n")
  }
}
