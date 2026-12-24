import Foundation
import SegnoClient

/// The words of an earlier queue's row.
enum QueueFacts {
  /// "just now", "5 minutes ago", "2 hours ago" on the same day, else as everywhere (design guide §8).
  static func time(_ playedAt: UInt64?, now: Date, calendar: Calendar = .current) -> String? {
    guard let playedAt else { return nil }
    let date = Date(ms: playedAt)
    let minutes = Int(now.timeIntervalSince(date) / 60)
    // The day counts before the minutes: 23:50 is yesterday at 00:05. A clock that is ahead says "just now".
    guard date > now || calendar.isDate(date, inSameDayAs: now) else {
      return AlbumFacts.relative(date, now: now, calendar: calendar)
    }
    if minutes < 1 { return "just now" }
    if minutes < 60 { return "\(counted(minutes, "minute")) ago" }
    return "\(counted(minutes / 60, "hour")) ago"
  }

  /// "10 earlier albums · 5 more after", where the covers have no room for all.
  static func cut(_ queue: EarlierQueue) -> String? {
    let (before, after) = (queue.leftOutBefore, queue.leftOutAfter)
    let words = line(before > 0 ? counted(before, "earlier album") : nil, after > 0 ? "\(after) more after" : nil)
    return words.isEmpty ? nil : words
  }

  /// "Omega · Epica" and "3rd of 7 · resumes here".
  static func cover(_ index: Int, of queue: EarlierQueue) -> String {
    let (album, count) = (queue.albums[index], Int(queue.leftOutBefore) + queue.albums.count + Int(queue.leftOutAfter))
    let resume = queue.albums.firstIndex { $0.resume != nil }
    let state =
      album.resume != nil
      ? "resumes here" : resume.map { index == $0 + 1 } == true ? "up next" : album.played ? "played" : nil
    let place = "\(ordinal(Int(queue.leftOutBefore) + index + 1)) of \(count)"
    return "\(line(album.title, album.artistName))\n\(line(place, state))"
  }

  /// "Playing, This Mac, now", "Pixel 9, 5 hours ago".
  static func spoken(_ queue: EarlierQueue, isPlaying: Bool, device: String?, time: String?) -> String {
    let state = isPlaying ? "Playing" : queue.songCount == 0 ? "No songs" : nil
    return [state, device, time].compactMap(\.self).joined(separator: ", ")
  }

  private static func ordinal(_ number: Int) -> String {
    let end =
      switch (number % 10, number % 100) {
      case (_, 11...13): "th"
      case (1, _): "st"
      case (2, _): "nd"
      case (3, _): "rd"
      default: "th"
      }
    return "\(number)\(end)"
  }
}
