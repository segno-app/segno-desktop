import SegnoClient

/// What the app itself has to say, in one file with the core's log (REQ-QLT-02). Never a token or a password.
enum Log {
  static func start(_ names: Names) {
    startLog(folder: names.logFolder.path)
    note("\(names.app) \(ThisMac.version) starts")
  }

  static func note(_ line: String) {
    writeLog(line: line)
  }

  /// A failure that the app went on after.
  static func failed(_ what: String, _ error: any Error) {
    note("failed: \(what): \(error)")
  }
}
