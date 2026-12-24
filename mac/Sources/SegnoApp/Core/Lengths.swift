/// "3:22", for a song. The part of a second is dropped, as for a place in it.
func clock(ms: UInt64) -> String {
  let seconds = ms / 1_000
  let rest = seconds % 60
  return "\(seconds / 60):\(rest < 10 ? "0" : "")\(rest)"
}

/// "3:22", rounded as Segno's lengths are.
func songLength(ms: UInt64) -> String { clock(ms: ms + 500) }

/// "1h 19m" for an album or a disc, "1 hour 19 minutes" for VoiceOver: the nearest minute, at least one. Nil for nothing.
func runtime(ms: UInt64, spoken: Bool = false) -> String? {
  guard ms > 0 else { return nil }
  let total = max(1, (ms + 30_000) / 60_000)
  let (hours, minutes) = (total / 60, total % 60)
  if !spoken { return hours > 0 ? "\(hours)h \(minutes)m" : "\(minutes)m" }
  let words = [
    hours > 0 ? counted(hours, "hour") : nil, minutes > 0 || hours == 0 ? counted(minutes, "minute") : nil,
  ]
  return words.compactMap(\.self).joined(separator: " ")
}

/// "1 album", "2,000 albums".
func counted(_ count: some BinaryInteger, _ word: String) -> String {
  "\(count.formatted()) \(word)\(count == 1 ? "" : "s")"
}

/// "Epica · 2021", without the parts that are not there.
func line(_ parts: String?...) -> String { line(parts) }

func line(_ parts: [String?]) -> String {
  parts.compactMap(\.self).filter { !$0.isEmpty }.joined(separator: " · ")
}
