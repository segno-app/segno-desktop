import SwiftUI

/// The end of the capsule: this Mac's speaker, which unfolds the volume, or the other device,
/// which opens Play On. While the music moves, a spinner.
struct CapsuleOutput: View {
  @Environment(Music.self) private var music
  @Binding var showsVolume: Bool
  @State private var showsPlayOn = false

  var body: some View {
    let player = music.player
    if music.live?.movingToId != nil {
      ProgressView().controlSize(.mini).frame(width: CapsuleGlyph.speaker.frame, height: CapsuleGlyph.speaker.frame)
    } else if let elsewhere = music.elsewhere {
      Button {
        showsPlayOn.toggle()
      } label: {
        DevicePill(device: elsewhere).contentShape(.capsule)
      }
      .modifier(QuietButton())
      .help("\(elsewhere.words) · Play On")
      .accessibilityLabel("Play On")
      .accessibilityValue(elsewhere.words)
      .popover(isPresented: $showsPlayOn, arrowEdge: .top) { PlayOnPopover() }
    } else {
      CapsuleButton(
        title: "Volume", symbol: SpeakerGlyph.name(volume: player.volume, isMuted: player.isMuted),
        glyph: player.isMuted ? .muted : .speaker, help: showsVolume ? "Hide Volume" : "Volume", isLit: showsVolume,
        hasPlate: true
      ) { showsVolume.toggle() }
      .accessibilityValue(showsVolume ? "Shown" : "Hidden")
    }
  }
}

/// Another device: a dot for what it does, its glyph and its name.
struct DevicePill: View {
  @Environment(Theme.self) private var theme
  let device: Elsewhere
  var mostWidth = CapsuleLayout.pillMaxWidth
  /// Else it is in the tooltip.
  var showsName = true
  /// Not in the toolbar, where the glass is the pill.
  var hasPlate = true

  var body: some View {
    HStack(spacing: 0) {
      dot.frame(width: 6, height: 6)
      Image(systemName: DeviceBadge.glyph(device.kind))
        .foregroundStyle(.white.opacity(look.glyph))
        .padding(.leading, 6)
      if showsName {
        Text(Words.name(ofDevice: device.name))
          .foregroundStyle(.white.opacity(look.name))
          .lineLimit(1)
          .frame(maxWidth: mostWidth - 56, alignment: .leading)
          .padding(.leading, 5)
      }
    }
    .font(.system(size: 12, weight: .medium))
    .padding(.leading, 10)
    .padding(.trailing, showsName ? 12 : 10)
    .frame(height: hasPlate ? CapsuleLayout.pillHeight : 28)
    .fixedSize()
    .background {
      if hasPlate {
        Capsule().fill(ground.opacity(look.ground)).overlay {
          Capsule().strokeBorder(ground.opacity(look.edge), lineWidth: 1)
        }
      }
    }
  }

  private struct Look {
    let ground, edge, glyph, name: Double
  }

  private var look: Look {
    switch device.state {
    case .playing: Look(ground: 0.14, edge: 0.28, glyph: 0.78, name: 0.88)
    case .paused: Look(ground: 0.07, edge: 0.13, glyph: 0.62, name: 0.72)
    case .offline: Look(ground: 0.04, edge: 0.08, glyph: 0.45, name: 0.50)
    }
  }

  private var ground: Color { device.state == .playing ? theme.fill : .white }

  @ViewBuilder private var dot: some View {
    switch device.state {
    case .playing: Circle().fill(theme.fill).shadow(color: theme.fill.opacity(0.7), radius: 3)
    case .paused: Circle().fill(.white.opacity(0.38))
    case .offline: Circle().strokeBorder(.white.opacity(0.36), lineWidth: 1.5)
    }
  }
}
