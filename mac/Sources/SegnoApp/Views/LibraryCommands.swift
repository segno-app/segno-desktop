import SegnoClient
import SwiftUI

/// The View and Library menus.
struct LibraryCommands: Commands {
  let model: AppModel
  @AppStorage(ratingBadgesKey) private var showsRatingBadges = true
  @AppStorage(Discography.groupedKey) private var groupsDiscography = true
  @FocusedValue(\.albumNeighbours) private var album

  private var navigation: LibraryNavigation { model.navigation }
  private var isConnected: Bool { model.music?.isConnected == true }
  /// Not beneath the sheet that saves the queue, nor without the window.
  private var canStep: Bool { isConnected && model.window.isOpen && model.queueColumn.saves == nil }
  /// Beneath Now Playing the album page is not what is shown.
  private var shownAlbum: AlbumNeighbours? { canStep && !model.nowPlaying.isShown ? album : nil }

  /// The keys are plain digits, so they are text's as long as there is some.
  var canRate: Bool { canStep && playingAlbum != nil && !model.search.fieldIsFocused }

  var body: some Commands {
    CommandGroup(after: .toolbar) {
      Button("Refresh") {
        if isConnected { model.music?.refresh() } else { model.music?.tryAgain() }
      }
      .keyboardShortcut("r")
      .disabled(model.music == nil)
      Divider()
      Toggle("Show Album Rating Badges", isOn: $showsRatingBadges)
      Toggle("Group Discography by Type", isOn: $groupsDiscography)
      Divider()
    }
    CommandMenu("Library") {
      Button("Back") { navigation.back() }
        .keyboardShortcut("[")
        .disabled(!canStep || !navigation.canGoBack)
      Button("Forward") { navigation.forward() }
        .keyboardShortcut("]")
        .disabled(!canStep || !navigation.canGoForward)
      Button("Up a Level", action: upALevel)
        .keyboardShortcut(.upArrow)
        .disabled(shownAlbum?.artist == nil)
      Divider()
      ForEach(Array(LibrarySection.switchable.enumerated()), id: \.element) { index, section in
        Button(section.title) { navigation.select(section) }
          .keyboardShortcut(KeyEquivalent(Character("\(index + 1)")))
      }
      .disabled(!canStep)
      Divider()
      // Not ⇧⌘[ and ⇧⌘]: a German keyboard needs ⌥ for the brackets.
      Button("Previous Album") { switchTo(album?.previous, -1) }
        .keyboardShortcut(.leftArrow, modifiers: [.command, .control])
        .disabled(shownAlbum?.previous == nil)
      Button("Next Album") { switchTo(album?.next, 1) }
        .keyboardShortcut(.rightArrow, modifiers: [.command, .control])
        .disabled(shownAlbum?.next == nil)
      Divider()
      Button("Search") { model.search.requestFocus() }
        .keyboardShortcut("f")
        .disabled(!canStep)
      Divider()
      Menu("Rating") {
        ForEach((0...5).reversed(), id: \.self) { stars in
          Button(stars == 0 ? "None" : String(repeating: "★", count: stars)) { rate(UInt8(stars)) }
            .keyboardShortcut(KeyEquivalent(Character("\(stars)")), modifiers: [])
        }
      }
      .disabled(!canRate)
    }
  }

  /// In a text field ⌘↑ goes to its beginning, but a menu gets the key first.
  private func upALevel() {
    if let text = TextKeys.editing {
      text.moveToBeginningOfDocument(nil)
    } else if let artist = album?.artist {
      navigation.open(.artist(artist))
    }
  }

  /// The one in Now Playing, while that is shown.
  private var playingAlbum: Album? {
    guard model.nowPlaying.isShown, let music = model.music else { return nil }
    return music.now?.albumID.flatMap { music.pages[album: $0].value?.album }
  }

  private func rate(_ stars: UInt8) {
    if let playingAlbum { model.music?.rate(playingAlbum, stars) }
  }

  private func switchTo(_ album: Album?, _ direction: Int) {
    if let album { navigation.switchAlbum(to: AlbumStub(album), direction: direction) }
  }
}
