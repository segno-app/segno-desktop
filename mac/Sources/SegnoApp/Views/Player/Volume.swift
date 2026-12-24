import SwiftUI

// This Mac's volume. Segno knows none, so there is none while the music is on another device (REQ-QUE-06).

/// Playback > Volume Up and Down.
enum VolumeStep {
  static func up(from volume: Double) -> Double { min(1, (volume * 10 + 1).rounded() / 10) }
  static func down(from volume: Double) -> Double { max(0, (volume * 10 - 1).rounded() / 10) }
}

/// The system's slider in white. Muted, it keeps its level and is dimmed; moved, it is heard again.
struct VolumeSlider: View {
  @Environment(Music.self) private var music

  var body: some View {
    let player = music.player
    Slider(value: Binding(get: { player.volume }, set: { music.setVolume($0) }), in: 0...1)
      .controlSize(.small)
      .tint(.white.opacity(0.85))
      .opacity(player.isMuted ? 0.5 : 1)
      .help("Volume")
      .accessibilityLabel("Volume")
  }
}

enum SpeakerGlyph {
  static func name(volume: Double, isMuted: Bool) -> String {
    if isMuted { return "speaker.slash.fill" }
    return volume < 0.34 ? "speaker.wave.1.fill" : volume < 0.67 ? "speaker.wave.2.fill" : "speaker.wave.3.fill"
  }
}

/// In the place of the song's line, until it is folded again: this Mac's glyph, which opens Play On, and the slider.
struct UnfoldedVolume: View {
  @Binding var showsPlayOn: Bool

  var body: some View {
    HStack(spacing: 0) {
      Button {
        showsPlayOn.toggle()
      } label: {
        Image(systemName: DeviceBadge.glyph(ThisMac.kind))
          .font(.system(size: 13))
          .foregroundStyle(.white.opacity(0.8))
          .frame(width: 28, height: 28)
          .contentShape(.rect)
      }
      .modifier(QuietButton())
      .help("Play On")
      .accessibilityLabel("Play On")
      .accessibilityValue("This Mac")
      .popover(isPresented: $showsPlayOn, arrowEdge: .top) { PlayOnPopover() }
      Divider().frame(height: 18).padding(.leading, 6)
      VolumeSlider().padding(.leading, 12)
    }
  }
}
