import Foundation
import Observation
import SegnoClient

/// Save Queue as Playlist (REQ-QUE-08): only the name is asked for.
@MainActor @Observable
final class SaveQueue: Identifiable {
  var name: String
  /// "2 albums, 26 songs, 2h 0m".
  let summary: String
  let spokenSummary: String
  private(set) var isSaving = false
  private(set) var isDone = false
  /// Why it was not saved, until the user has seen it.
  var failure: String?

  @ObservationIgnored private let music: Music
  @ObservationIgnored private let queueID: String

  /// Nil while nothing is queued.
  init?(_ music: Music, today: Date = .now) {
    let songs = music.queue.rows.songs
    guard !songs.isEmpty, let queueID = music.live?.queue?.id else { return nil }
    (self.music, self.queueID) = (music, queueID)
    name = Self.name(for: songs, today: today)
    summary = Self.summary(of: songs)
    spokenSummary = Self.summary(of: songs, spoken: true)
  }

  private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
  var canSave: Bool { !trimmed.isEmpty && !isSaving }

  func save() async {
    guard canSave else { return }
    isSaving = true
    defer { isSaving = false }
    do {
      _ = try await music.core.saveQueue(name: trimmed, queueId: queueID)
      isDone = true
    } catch {
      failure = Words.of(read: error)
    }
  }

  /// The albums in the queue's order: "Omega", "Omega, Amaranthe", "Omega + 2 more". Without any, the day.
  static func name(for songs: [QueueSong], today: Date, calendar: Calendar = .current) -> String {
    var seen: Set<String> = []
    let albums = songs.compactMap(\.song).filter {
      !$0.albumName.isEmpty && seen.insert($0.albumId ?? $0.albumName).inserted
    }.map(\.albumName)
    switch albums.count {
    case 0:
      let day = calendar.gregorian.dateComponents([.year, .month, .day], from: today)
      return "Queue \([day.year, day.month, day.day].map { String(format: "%02d", $0 ?? 0) }.joined(separator: "-"))"
    case 1, 2: return albums.joined(separator: ", ")
    default: return "\(albums[0]) + \(albums.count - 1) more"
    }
  }

  static func summary(of songs: [QueueSong], spoken: Bool = false) -> String {
    let albums = Set(songs.compactMap(\.albumID)).count
    return [
      albums > 0 ? counted(albums, "album") : nil, counted(songs.count, "song"),
      runtime(ms: songs.lengthMs, spoken: spoken),
    ].compactMap(\.self).joined(separator: ", ")
  }
}
