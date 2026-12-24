import AppKit

/// One app per user: a second one with the same token would fight the first for the music (REQ-DSK-02). macOS sees to it
/// only for a start through the Finder or the Dock, and not for a copy in another folder.
///
/// The lock is on a file that holds the process id while the app runs, and nothing while it ends.
final class SingleInstance {
  enum Found {
    case none(SingleInstance)
    case running(pid_t)
    /// The other one does not end.
    case stuck
  }

  private let file: Int32
  /// The one before this ended without quitting: a crash, or it was killed.
  let lastRunBroke: Bool

  private init(file: Int32) {
    self.file = file
    lastRunBroke = Self.holder(file) != nil
    write("\(getpid())")
  }

  deinit {
    close(file)
  }

  /// Waits for one that is ending, `longest` seconds at most. Its last words take two.
  static func take(_ path: URL, longest: TimeInterval = 10) throws -> Found {
    try FileManager.default.createDirectory(at: path.deletingLastPathComponent(), withIntermediateDirectories: true)
    let file = open(path.path, O_RDWR | O_CREAT | O_CLOEXEC, 0o600)
    guard file >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
    let end = Date(timeIntervalSinceNow: longest)
    while flock(file, LOCK_EX | LOCK_NB) != 0 {
      if let holder = holder(file) {
        close(file)
        return .running(holder)
      }
      guard Date() < end else {
        close(file)
        return .stuck
      }
      usleep(50_000)
    }
    return .none(SingleInstance(file: file))
  }

  private static func holder(_ file: Int32) -> pid_t? {
    var text = [UInt8](repeating: 0, count: 16)
    let count = pread(file, &text, text.count, 0)
    return pid_t(String(decoding: text.prefix(max(count, 0)), as: UTF8.self))
  }

  private func write(_ text: String) {
    ftruncate(file, 0)
    pwrite(file, text, text.utf8.count, 0)
  }

  /// The app quits. The next start waits for its end.
  func ends() {
    write("")
  }

  /// Brings the running app to the front, as a click on it in the Dock does.
  static func show(_ process: pid_t, silent: Bool) {
    guard let place = NSRunningApplication(processIdentifier: process)?.bundleURL else { return }
    // Or macOS may take this one, which is just starting, for the app that runs.
    NSApplication.shared.setActivationPolicy(.prohibited)
    let how = NSWorkspace.OpenConfiguration()
    how.activates = !silent
    let done = DispatchSemaphore(value: 0)
    NSWorkspace.shared.openApplication(at: place, configuration: how) { _, _ in done.signal() }
    _ = done.wait(timeout: .now() + 5)
  }
}
