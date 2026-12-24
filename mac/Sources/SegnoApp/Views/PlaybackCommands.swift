import SegnoClient
import SwiftUI

/// The Playback menu.
struct PlaybackCommands: Commands {
  let model: AppModel

  private var music: Music? { model.music.flatMap { $0.isConnected ? $0 : nil } }

  var body: some Commands {
    CommandMenu("Playback") {
      Button(music?.showsPause == true ? "Pause" : "Play") {
        music?.space(in: TextKeys.editing)
      }
      .keyboardShortcut(.space, modifiers: [])
      .disabled(music?.now == nil)
      Divider()
      Button("Previous Track") {
        if let text = TextKeys.editing { text.moveToBeginningOfLine(nil) } else { music?.previous() }
      }
      .keyboardShortcut(.leftArrow)
      .disabled(music?.canGoBack != true)
      Button("Next Track") {
        if let text = TextKeys.editing { text.moveToEndOfLine(nil) } else { music?.next() }
      }
      .keyboardShortcut(.rightArrow)
      .disabled(music?.canGoNext != true)
      if music?.live?.queue?.station != nil {
        Button("Skip Album") { music?.skipAlbum() }
          .keyboardShortcut(.rightArrow, modifiers: [.command, .option])
          .disabled(music?.canSkipAlbum != true)
      }
      Divider()
      modeItems
      Divider()
      volumeItems
      Divider()
      Button("New Queue") {
        if let text = TextKeys.editing { text.deleteToBeginningOfLine(nil) } else { music?.startQueue() }
      }
      .keyboardShortcut(.delete)
      .disabled(music?.canStartQueue != true)
    }
  }

  private var modeItems: some View {
    Group {
      Toggle("Shuffle", isOn: Binding(get: { music?.shuffles == true }, set: { _ in music?.toggleShuffle() }))
      Picker("Repeat", selection: Binding(get: { music?.repeats ?? .off }, set: { music?.setRepeat($0) })) {
        Text("Off").tag(Repeat.off)
        Text("Queue").tag(Repeat.all)
        Text("Song").tag(Repeat.one)
      }
    }
    .disabled(music?.hasModes != true)
  }

  /// This Mac's only, so they are off while the music is elsewhere.
  private var volumeItems: some View {
    Group {
      Button("Volume Up") { music.map { $0.setVolume(VolumeStep.up(from: $0.player.volume)) } }
        .keyboardShortcut(.upArrow, modifiers: [.command, .option])
      Button("Volume Down") { music.map { $0.setVolume(VolumeStep.down(from: $0.player.volume)) } }
        .keyboardShortcut(.downArrow, modifiers: [.command, .option])
      Button(music?.player.isMuted == true ? "Unmute" : "Mute") { music?.toggleMute() }
        .keyboardShortcut("m", modifiers: [.command, .option])
    }
    .disabled(music?.hasVolume != true)
  }
}
