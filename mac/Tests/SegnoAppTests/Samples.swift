import CoreGraphics
import Foundation
import ImageIO
import SegnoClient
import UniformTypeIdentifiers

extension Palette {
  static let blue = Palette(raw: 0x2040F0, text: 0x90A0FF, onAccent: 0xFFFFFF, backdrop: 0x102080, strength: 1)
}

extension Album {
  static func sample(_ id: String, _ change: (inout Album) -> Void = { _ in }) -> Album {
    var album = Album(
      id: id, name: "Album \(id)", letter: "A", artistName: "Epica", credit: [], artists: [], isCompilation: false,
      year: nil, originalYear: nil,
      releaseTypes: [], genres: [], recordLabel: nil, catalogNumber: nil, editionTitle: nil, editionYear: nil,
      media: nil,
      audioFormat: nil, songCount: 0, durationMs: 0, discs: [], cover: nil, accent: nil, createdAt: nil, userRating: 0,
      playCount: 0, lastListenedAt: nil, lastStartedAt: nil, progress: nil, resume: nil, section: .albums)
    change(&album)
    return album
  }
}

extension Artist {
  static func sample(_ name: String, letter: String = "A", _ change: (inout Artist) -> Void = { _ in }) -> Artist {
    var artist = Artist(
      id: name, name: name, sortName: name, letter: letter, genres: [], albumCount: 0, releaseCount: 0, songCount: 0,
      cover: nil,
      accent: nil, meanRating: nil, playCount: 0, lastPlayedAt: nil)
    change(&artist)
    return artist
  }
}

extension Song {
  static func sample(_ id: String, disc: UInt32? = nil, subtitle: String? = nil) -> Song {
    Song(
      id: id, title: "Song \(id)", albumId: "al", albumName: "", artistName: "Epica", albumArtistName: "Epica",
      credit: [], track: 1, disc: disc, discSubtitle: subtitle, year: nil, durationMs: 202_000, cover: nil)
  }
}

extension Live {
  /// A queue with songs of two albums at its second place.
  static func sample(state: QueueState, here: Here? = nil, holder: String? = nil, station: String? = nil) -> Live {
    let queue = Queue(
      id: "q", name: "", items: ["s1", "s2", "s3"], albumIds: ["al1", "al2", "al2"], currentIndex: 1, state: state,
      finished: false, shuffle: false, repeat: .off, station: station, playlistId: nil,
      now: Now(
        songId: "s2", title: "", artistName: "", artistId: nil, albumId: "al2", albumName: "", year: nil, cover: nil,
        durationMs: 0, albumRating: 0), holderId: holder)
    let devices = ["mac", "pixel"].map { id in
      Device(
        id: id, name: id == "mac" ? "Mac" : "Pixel 9", appName: "Segno", kind: id == "mac" ? .laptop : .phone,
        online: true, isHolder: id == holder, canPlay: true)
    }
    return Live(
      queue: queue, devices: devices, playTargetId: nil, lastPlayer: nil, nextStation: nil, place: nil, here: here,
      nowPlayingAlbumId: nil, canGoNext: true, canGoBack: true, movingToId: nil, lost: nil)
  }
}

/// A file with a picture of one colour.
func writePicture(_ width: Int, to url: URL) throws {
  struct NoPicture: Error {}
  let context = CGContext(
    data: nil, width: width, height: width, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
    bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
  context?.setFillColor(red: 0.2, green: 0.4, blue: 0.9, alpha: 1)
  context?.fill(CGRect(x: 0, y: 0, width: width, height: width))
  guard let image = context?.makeImage(),
    let file = CGImageDestinationCreateWithURL(url as CFURL, UTType.jpeg.identifier as CFString, 1, nil)
  else { throw NoPicture() }
  CGImageDestinationAddImage(file, image, nil)
  guard CGImageDestinationFinalize(file) else { throw NoPicture() }
}

/// Waits for it, however slow the computer is.
@MainActor
func eventually(_ holds: () -> Bool) async throws -> Bool {
  let end = ContinuousClock.now + .seconds(30)
  while !holds(), ContinuousClock.now < end { try await Task.sleep(for: .milliseconds(5)) }
  return holds()
}
