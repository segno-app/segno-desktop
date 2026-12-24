import Foundation

/// Every name that keeps a development build apart from the installed app (REQ-MAC-02,
/// REQ-QLT-05). All follow from the one name that scripts/build-app gives the bundle. The script makes the bundle id
/// from it too, and the settings go by that.
struct Names: Sendable {
  static let released = "Segno"
  static let this = Names(bundle: Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String)

  /// What the user and Segno's Devices page see. The folders and the Keychain entry are called the same.
  let app: String
  let isDevelopment: Bool
  private let environment: [String: String]

  /// Whatever does not say that it is the released app is a development build, so no mistake in a build can bring one to
  /// a server in daily use.
  init(bundle name: String?, environment: [String: String] = ProcessInfo.processInfo.environment) {
    self.environment = environment
    isDevelopment = name != Self.released
    app = isDevelopment ? "\(Self.released) Dev" : Self.released
  }

  /// The app in `Segno-Device`.
  var short: String { isDevelopment ? "segno-macos-dev" : "segno-macos" }

  /// Of what is dragged in the app. scripts/build-app declares it, from the bundle id.
  var dragType: String { "io.github.segno-app.\(app.replacing(" ", with: "-").lowercased()).music" }

  /// Behind the computer's name.
  var deviceSuffix: String { isDevelopment ? " (Dev)" : "" }

  /// For what has to last.
  var dataFolder: URL { .applicationSupportDirectory.appending(path: app) }
  /// For what can be read again.
  var cacheFolder: URL { .cachesDirectory.appending(path: app) }
  var logFolder: URL { .libraryDirectory.appending(path: "Logs").appending(path: app) }

  /// Where a development build may always sign in to.
  private static let thisComputer: Set = ["localhost", "127.0.0.1", "::1"]

  /// `address` is in the form the core gives it. A development build stays away from every server that is not named as a
  /// test server: SEGNO_APP_TEST_SERVERS has the hosts, with commas between them.
  func maySignIn(to address: String) -> Bool {
    guard isDevelopment else { return true }
    guard let host = URL(string: address)?.host(percentEncoded: false) else { return false }
    let named = (testSetting("SEGNO_APP_TEST_SERVERS") ?? "").split(separator: ",")
    return Self.thisComputer.contains(host) || named.contains { $0.trimmingCharacters(in: .whitespaces) == host }
  }

  /// A setting for tests, which the released app does not have.
  func testSetting(_ name: String) -> String? {
    isDevelopment ? environment[name] : nil
  }

  /// SEGNO_APP_SIGN_IN = user@address, with the password in the file SEGNO_APP_PASSWORD_FILE.
  func testSignIn() throws -> (user: String, address: String, password: String)? {
    guard let who = testSetting("SEGNO_APP_SIGN_IN"), let at = who.lastIndex(of: "@"),
      let file = testSetting("SEGNO_APP_PASSWORD_FILE")
    else { return nil }
    let password = try String(contentsOfFile: file, encoding: .utf8).trimmingCharacters(in: .newlines)
    return (String(who[..<at]), String(who[who.index(after: at)...]), password)
  }

  /// A test run or one by a script: no sound, no window in the way, no question from the Keychain.
  var isSilent: Bool { testSetting("SEGNO_APP_SILENT") != nil }
}
