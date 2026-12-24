import Foundation
import SegnoClient

/// The user's time zone, for the core's headings (REQ-BRW-03).
final class LocalZone: Zone {
  func offset(at: UInt64) -> Int32 {
    Int32(TimeZone.current.secondsFromGMT(for: Date(ms: at)))
  }
}

extension Date {
  /// A moment as the core writes it: milliseconds since 1970.
  init(ms: UInt64) {
    self.init(timeIntervalSince1970: Double(ms) / 1_000)
  }

  /// Now, to the minute: the parts of a page that show a time stay equal, and are not drawn again, for so long.
  static var currentMinute: Date {
    Date(timeIntervalSinceReferenceDate: (Date.timeIntervalSinceReferenceDate / 60).rounded(.down) * 60)
  }
}

extension Calendar {
  /// The Gregorian calendar in this one's time zone: English month names belong to it, whatever calendar the Mac uses.
  var gregorian: Calendar {
    var gregorian = Calendar(identifier: .gregorian)
    gregorian.timeZone = timeZone
    return gregorian
  }
}

/// The names of the months in English, like the rest of the app.
enum EnglishMonth {
  private static let calendar: Calendar = {
    var calendar = Calendar(identifier: .gregorian)
    calendar.locale = Locale(identifier: "en_US_POSIX")
    return calendar
  }()

  /// "November" for 11.
  static func name(_ month: Int) -> String { calendar.standaloneMonthSymbols[month - 1] }

  /// "Nov" for 11.
  static func short(_ month: Int) -> String { calendar.shortStandaloneMonthSymbols[month - 1] }
}
