import Foundation
import Testing

/// A folder of a test's own, gone with it.
final class TestFolder: Sendable {
  let url = FileManager.default.temporaryDirectory.appending(path: "segno-tests-\(UUID().uuidString)")

  /// Settings in a file there. A suite with a mere name would leave a file in the user's Library.
  func settings() throws -> UserDefaults {
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return try #require(UserDefaults(suiteName: url.appending(path: "settings").path))
  }

  deinit {
    try? FileManager.default.removeItem(at: url)
  }
}
