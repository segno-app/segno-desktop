import Foundation
import Observation

/// Whether the queue column is shown (REQ-QUE-01). Only the user decides that, and it is remembered.
@MainActor @Observable
final class QueueColumn {
  static let shownKey = "queue-column-shown"

  @ObservationIgnored private let settings: UserDefaults
  @ObservationIgnored private let nowPlaying: NowPlaying

  var isShown: Bool { didSet { settings.set(isShown, forKey: Self.shownKey) } }
  /// It steps aside for Now Playing.
  var isVisible: Bool { isShown && !nowPlaying.isShown }
  /// Grows with ⌘L: the list goes to the current song.
  private(set) var currentRequests = 0
  /// The sheet that asks for a playlist's name is open.
  var saves: SaveQueue?

  init(settings: UserDefaults, nowPlaying: NowPlaying) {
    self.settings = settings
    self.nowPlaying = nowPlaying
    isShown = settings.object(forKey: Self.shownKey) as? Bool ?? true
  }

  func toggle() {
    let isVisible = isVisible
    nowPlaying.close()
    isShown = !isVisible
  }

  /// In the list of Now Playing when that is there.
  func goToCurrentSong() {
    if !nowPlaying.isShown || !nowPlaying.showsList {
      nowPlaying.close()
      if !isShown { isShown = true }
    }
    currentRequests += 1
  }
}
