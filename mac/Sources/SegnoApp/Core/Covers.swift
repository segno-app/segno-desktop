import Foundation
import ImageIO
import SegnoClient

/// Covers, decoded for the screen (REQ-BRW-11). Segno's files, their place on disk and its limit are the core's.
@MainActor
final class Covers {
  /// Segno draws covers in these widths, in pixels. A cover is decoded once in each and scaled to its place by the GPU, so
  /// a window that is resized decodes nothing.
  enum Width: UInt32, CaseIterable {
    /// Rows of songs and artists, the queue, the player and the backdrop.
    case small = 192
    /// Wherever an album or a playlist opens: its page begins with this picture, enlarged.
    case standard = 472
    /// The album page's cover.
    case large = 960
    /// Now Playing.
    case full = 1_440
  }

  struct Damaged: Error {}

  /// The core's `cover`: the file of a cover, or a new copy of it when the last one is damaged.
  typealias File = @Sendable (_ cover: Cover, _ pixels: UInt32, _ again: Bool) async throws -> String

  private struct Key: Hashable {
    let cover: String
    let width: Width
    var name: NSString { "\(cover) \(width.rawValue)" as NSString }
  }

  private let file: File
  private let images: NSCache<NSString, CGImage>
  /// All who ask for the same picture meanwhile share its one task.
  private var loading: [Key: Task<CGImage, any Error>] = [:]

  init(images: NSCache<NSString, CGImage> = NSCache(), file: @escaping File) {
    (self.images, self.file) = (images, file)
    images.countLimit = 1_000
    images.totalCostLimit = 128 * 1_024 * 1_024
  }

  /// What a view can show in its first frame: the picture, or the same cover in another width until it is there.
  func ready(_ cover: Cover, _ width: Width) -> CGImage? {
    let others = Width.allCases.reversed().filter { $0 != width }
    return ([width] + others).lazy.compactMap { self.images.object(forKey: Key(cover: cover.id, width: $0).name) }.first
  }

  func image(_ cover: Cover, _ width: Width) async throws -> CGImage {
    let key = Key(cover: cover.id, width: width)
    if let image = images.object(forKey: key.name) { return image }
    if let task = loading[key] { return try await task.value }
    let task = Task { [file] in
      defer { loading[key] = nil }
      let image = try await Self.read(cover, width, file)
      images.setObject(image, forKey: key.name, cost: image.width * image.height * 4)
      return image
    }
    loading[key] = task
    return try await task.value
  }

  /// Off the main actor, with the pixels ready to draw.
  @concurrent
  private nonisolated static func read(_ cover: Cover, _ width: Width, _ file: File) async throws -> CGImage {
    for again in [false, true] {
      let path = try await file(cover, width.rawValue, again)
      let now = [kCGImageSourceShouldCacheImmediately: true] as CFDictionary
      if let source = CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, nil),
        let image = CGImageSourceCreateImageAtIndex(source, 0, now),
        // Only now it knows whether the file goes to the end of the picture.
        CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete
      {
        return image
      }
    }
    Log.note("the cover \(cover.id) is damaged at Segno")
    throw Damaged()
  }
}
