import SegnoClient

/// A device as the glyph of its kind, with its name as the tooltip and for VoiceOver.
struct DeviceBadge: Equatable {
  let name: String
  let glyph: String
  let isThis: Bool

  init(_ writer: Writer, thisDevice: String) {
    isThis = writer.deviceId == thisDevice
    name = isThis ? "This Mac" : Words.name(ofDevice: writer.deviceName)
    glyph = Self.glyph(isThis ? ThisMac.kind : writer.kind ?? .other)
  }

  /// Nil for a device that Segno does not know any more.
  init?(known writer: Writer?, thisDevice: String) {
    guard let writer, writer.kind != nil || writer.deviceId == thisDevice else { return nil }
    self.init(writer, thisDevice: thisDevice)
  }

  static func glyph(_ kind: Kind) -> String {
    switch kind {
    case .phone: "smartphone"
    case .tablet: "ipad.landscape"
    case .laptop: "laptopcomputer"
    case .desktop: "desktopcomputer"
    case .car: "car"
    case .web: "globe"
    case .other: "hifispeaker"
    }
  }
}

/// The mark of what is on (design guide §5): another device's glyph in the plain ink, or this Mac's speaker in the album's
/// colour, with waves while it plays.
struct PlayingGlyph: Equatable {
  static let playsHere = "speaker.wave.2.fill"

  let name: String
  let isHere: Bool
  /// For VoiceOver.
  let words: String

  init(output: Device?, plays: Bool) {
    isHere = output == nil
    name = output.map { DeviceBadge.glyph($0.kind) } ?? (plays ? Self.playsHere : "speaker.fill")
    let state = plays ? "Playing" : "Paused"
    words = output.map { $0.online ? "\(state) on \($0.name)" : "Paused, \($0.name) is offline" } ?? state
  }
}

extension Music {
  var playingGlyph: PlayingGlyph { PlayingGlyph(output: output, plays: plays) }
}
