import SwiftUI

/// In the toolbar while Now Playing is shown: this Mac, which opens Play On, and its speaker, which
/// unfolds the volume; or the device that plays. While the music moves, a spinner.
struct NowPlayingOutput: View {
  /// As the system dims its own buttons in a window that is not active. It does not do so for these.
  private static let inactive = 0.33
  private static let height: CGFloat = 28

  @Environment(Music.self) private var music
  @Environment(NowPlaying.self) private var nowPlaying
  @Environment(\.appearsActive) private var appearsActive
  let layout: NowPlayingToolbarLayout
  @State private var showsPlayOn = false
  @State private var isHovered = false
  /// Of the volume, each of which starts the wait again.
  @State private var changes = 0

  private struct Level: Equatable {
    let volume: Double
    let isMuted: Bool
  }

  private struct Wait: Equatable {
    let isOn: Bool
    let changes: Int
  }

  var body: some View {
    let player = music.player
    Group {
      if music.live?.movingToId != nil {
        ProgressView().controlSize(.small).frame(width: 32, height: Self.height)
      } else if let elsewhere = music.elsewhere {
        Button {
          showsPlayOn.toggle()
        } label: {
          DevicePill(device: elsewhere, mostWidth: 140, showsName: layout.showsNames, hasPlate: false)
        }
        .help("\(elsewhere.words) · Play On")
        .accessibilityLabel("Play On")
        .accessibilityValue(elsewhere.words)
        .popover(isPresented: $showsPlayOn, arrowEdge: .bottom) { PlayOnPopover() }
      } else {
        thisMac
      }
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .opacity(appearsActive ? 1 : Self.inactive)
    .onHover { isHovered = $0 }
    .onChange(of: Level(volume: player.volume, isMuted: player.isMuted)) {
      // Beneath the pages' toolbar it is only hidden.
      guard nowPlaying.isShown, music.hasVolume else { return }
      changes += 1
      show(true)
    }
    .onChange(of: music.elsewhere != nil) { show(false) }
    .task(id: Wait(isOn: nowPlaying.showsVolume && !isHovered && !showsPlayOn, changes: changes)) {
      guard nowPlaying.showsVolume, !isHovered, !showsPlayOn else { return }
      do { try await music.wait(PlayerCapsule.foldsAfter) } catch { return }
      show(false)
    }
    // Out of the toolbar it gets no exit of the pointer.
    .onDisappear {
      isHovered = false
      show(false)
    }
  }

  private var thisMac: some View {
    HStack(spacing: 0) {
      Button {
        showsPlayOn.toggle()
      } label: {
        Image(systemName: DeviceBadge.glyph(ThisMac.kind))
          .toolbarSymbol()
          .frame(width: 32, height: Self.height)
          .contentShape(.rect)
      }
      .help("Play On")
      .accessibilityLabel("Play On")
      .accessibilityValue("This Mac")
      .popover(isPresented: $showsPlayOn, arrowEdge: .bottom) { PlayOnPopover() }
      Divider().frame(height: 18).padding(.horizontal, 6)
      HStack(spacing: 0) {
        if nowPlaying.showsVolume {
          VolumeSlider()
            .frame(width: layout.slider)
            .padding(.leading, 6)
            .padding(.trailing, 8)
            .transition(.opacity)
        }
        speaker
      }
      .scrollsVolume()
    }
  }

  private var speaker: some View {
    let (player, isLit) = (music.player, nowPlaying.showsVolume)
    return Button {
      show(!isLit)
    } label: {
      Image(systemName: SpeakerGlyph.name(volume: player.volume, isMuted: player.isMuted))
        .imageScale(.medium)
        .fontWeight(.light)
        .foregroundStyle(.white.opacity(isLit ? 1 : player.isMuted ? 0.42 : 0.82))
        .frame(width: Self.height, height: Self.height)
        .background { if isLit { Circle().fill(.white.opacity(0.16)) } }
        .contentShape(.rect)
    }
    .help(isLit ? "Hide Volume" : "Volume")
    .accessibilityLabel("Volume")
    .accessibilityValue(isLit ? "Shown" : "Hidden")
  }

  private func show(_ isShown: Bool) {
    guard nowPlaying.showsVolume != isShown else { return }
    withAnimation(.volume) { nowPlaying.showsVolume = isShown }
  }
}
