import SwiftUI

/// The queue's items in File, Edit and View.
struct QueueCommands: Commands {
  let model: AppModel
  @FocusedValue(\.queueRemoval) private var removal

  private var nowPlaying: NowPlaying { model.nowPlaying }
  /// Nil also without the window: what these do could not be seen, and the sheet would wait for it.
  private var music: Music? { model.window.isOpen ? model.music.flatMap { $0.isConnected ? $0 : nil } : nil }

  var canSave: Bool { music?.queue.isEmpty == false && model.queueColumn.saves == nil }

  var canShowNowPlaying: Bool { nowPlaying.hasSong && music != nil }

  var body: some Commands {
    // One window, so there is no other new item.
    CommandGroup(replacing: .newItem) {
      Button("Save Queue as Playlist…") { model.queueColumn.saves = music.flatMap { SaveQueue($0) } }
        .keyboardShortcut("s")
        .disabled(!canSave)
    }
    CommandGroup(after: .pasteboard) {
      // The list has the keyboard, not a text field, whenever this is on.
      Button("Remove from Queue") { removal?.perform() }
        .keyboardShortcut(.delete, modifiers: [])
        .disabled(removal == nil)
    }
    CommandGroup(before: .toolbar) {
      Button(model.queueColumn.isVisible ? "Hide Queue" : "Show Queue") { model.queueColumn.toggle() }
        .keyboardShortcut("i", modifiers: [.command, .option])
        .disabled(music == nil)
      Button("Go to Current Song") { model.queueColumn.goToCurrentSong() }
        .keyboardShortcut("l")
        .disabled(music?.queue.current == nil)
      Button(nowPlaying.isShown ? "Hide Now Playing" : "Show Now Playing") { nowPlaying.toggle() }
        .keyboardShortcut("e")
        .disabled(!canShowNowPlaying)
      Toggle("Automatically Show Now Playing", isOn: Bindable(nowPlaying).opensItself)
      Divider()
    }
  }
}
