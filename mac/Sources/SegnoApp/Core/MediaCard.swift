import SegnoClient

/// What macOS's Now Playing shows and offers (REQ-MAC-05): the song that the player shows, whichever device plays it.
struct MediaCard: Equatable {
  let title: String
  let artistName: String
  let albumName: String
  let cover: Cover?
  /// From here macOS runs the time by itself. It changes with a pause, a seek or another song, never by the second.
  let place: Place
  /// Only then may it say that it plays: macOS gives the media keys to the app that said so last, and another player may be
  /// the one that is heard.
  let playsHere: Bool
  let canGoNext: Bool
  let canGoBack: Bool
  let canSeek: Bool
}

/// What a media key, Control Center, the lock screen or a headphone's button asks for.
enum MediaKey: Equatable {
  /// The keyboard's key.
  case toggle
  /// Of a headphone, and what Control Center shows: Play unless this Mac plays. macOS does not tell the two apart.
  case play, pause
  case next, previous
  case seek(seconds: Double)
}

extension Music {
  var mediaCard: MediaCard? {
    now.map { now in
      MediaCard(
        title: now.title, artistName: now.artistName, albumName: now.albumName, cover: now.cover, place: position.place,
        playsHere: live?.here?.playing == true, canGoNext: canGoNext, canGoBack: canGoBack, canSeek: canSeek)
    }
  }

  /// This Mac is heard, or is about to be.
  private var isHeardHere: Bool {
    live?.here?.playing ?? (live?.queue?.state == .playing && live?.queue?.holderId == account.deviceID)
  }

  func take(_ key: MediaKey) {
    Log.note("media key: \(key)")
    guard now != nil else { return }
    switch key {
    // macOS sends it for a headphone too, so a queue that is over starts here. All else is the window's button.
    case .toggle: if isOver, !showsPause { start(.playHere) } else { playOrPause() }
    case .play: playHere()
    case .pause: pauseHere()
    case .next: if canGoNext { next() }
    case .previous: if canGoBack { previous() }
    case .seek(let seconds): if seconds.isFinite { seek(to: UInt64(max(0, seconds) * 1_000)) }
    }
  }

  /// The music comes to the Mac whose button was pressed.
  private func playHere() {
    guard !isHeardHere else { return }
    start(.playHere)
  }

  /// For headphones, which macOS does not tell from Control Center: it never pauses another device. The core also takes
  /// back what is only about to start here, or the song would come from the loudspeakers.
  func pauseHere() {
    // The core does not know yet of a searched song that waits for its album.
    songIsNotForHere = true
    core.press(press: .pauseHere)
  }
}
