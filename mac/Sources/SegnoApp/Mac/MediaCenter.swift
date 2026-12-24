import AppKit
import MediaPlayer
import SegnoClient

/// macOS's Now Playing: the media keys, Control Center and the lock screen (REQ-MAC-05). It gets text and a picture, never
/// an address.
@MainActor
final class MediaCenter {
  /// Of `MPRemoteCommandCenter`. Partial, because the one for seeking has a type of its own.
  typealias Command = PartialKeyPath<MPRemoteCommandCenter> & Sendable

  /// What macOS is told, and what it asks for. A test brings its own.
  struct System {
    let show: ([String: Any]?, MPNowPlayingPlaybackState) -> Void
    /// Calls for each press, with the place in seconds if it has one.
    let listen: (Command, @escaping @MainActor (Double?) -> Void) -> Void
    let enable: (Command, Bool) -> Void
  }

  private struct Offer {
    let command: Command
    let key: (Double?) -> MediaKey?
    let works: (MediaCard) -> Bool
  }

  private static let offers = [
    Offer(command: \.togglePlayPauseCommand, key: { _ in .toggle }, works: { _ in true }),
    Offer(command: \.playCommand, key: { _ in .play }, works: { _ in true }),
    Offer(command: \.pauseCommand, key: { _ in .pause }, works: { _ in true }),
    Offer(command: \.nextTrackCommand, key: { _ in .next }, works: \.canGoNext),
    Offer(command: \.previousTrackCommand, key: { _ in .previous }, works: \.canGoBack),
    Offer(command: \.changePlaybackPositionCommand, key: { $0.map { .seek(seconds: $0) } }, works: \.canSeek),
  ]

  /// After a cover that could not be read.
  static let pauseBeforeRetry: Duration = .seconds(5)

  private let model: AppModel
  private let system: System
  private let wait: Wait
  private var following: Task<Void, Never>?
  private(set) var card: MediaCard?
  /// Of the song's cover. The picture is nil until it is read. The songs of an album share it.
  private var artwork: (cover: Cover, picture: MPMediaItemArtwork?)?
  private var reading: Task<Void, Never>?

  init(_ model: AppModel, system: System, wait: @escaping Wait = realWait) {
    (self.model, self.system, self.wait) = (model, system, wait)
    for offer in Self.offers {
      system.listen(offer.command) { seconds in offer.key(seconds).map { model.music?.take($0) } }
    }
    enable()
    following = Task { [weak self] in
      for await card in Observations({ model.music?.mediaCard }) { self?.follow(card) }
    }
  }

  isolated deinit {
    following?.cancel()
    reading?.cancel()
  }

  /// The app quits.
  func end() {
    following?.cancel()
    follow(nil)
  }

  private func follow(_ card: MediaCard?) {
    guard card != self.card else { return }
    self.card = card
    enable()
    if card?.cover != artwork?.cover { read(card?.cover) }
    show()
  }

  /// Nothing works without a song.
  private func enable() {
    for offer in Self.offers { system.enable(offer.command, card.map { offer.works($0) } ?? false) }
  }

  private func show() {
    guard let card else { return system.show(nil, .stopped) }
    let info = Self.info(card, elapsedMs: model.music?.position.ms ?? 0, artwork: artwork?.picture)
    system.show(info, card.playsHere ? .playing : .paused)
  }

  /// Twice at most. After that the next change tries again. A new song ends it, so a late answer changes nothing.
  private func read(_ cover: Cover?) {
    reading?.cancel()
    artwork = cover.map { ($0, nil) }
    guard let cover, let covers = model.music?.covers else { return }
    reading = Task { [weak self, wait] in
      for again in [true, false] {
        do {
          let picture = Self.artwork(try await covers.image(cover, .standard))
          guard !Task.isCancelled else { return }
          self?.artwork = (cover, picture)
          self?.show()
          return
        } catch {
          guard !Task.isCancelled else { return }
          Log.failed("the cover for Now Playing", error)
        }
        if again { do { try await wait(Self.pauseBeforeRetry) } catch { return } }
      }
      self?.artwork = nil
    }
  }

  /// While another device plays, macOS is told of a pause (`playsHere`), so the time in Control Center stands still.
  /// It is right again with each change.
  static func info(_ card: MediaCard, elapsedMs: UInt64, artwork: MPMediaItemArtwork?) -> [String: Any] {
    var info: [String: Any] = [
      MPMediaItemPropertyTitle: card.title,
      MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
      MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(elapsedMs) / 1_000,
      MPNowPlayingInfoPropertyPlaybackRate: card.playsHere && card.place.running ? 1.0 : 0.0,
    ]
    if !card.artistName.isEmpty { info[MPMediaItemPropertyArtist] = card.artistName }
    if !card.albumName.isEmpty { info[MPMediaItemPropertyAlbumTitle] = card.albumName }
    if card.place.durationMs > 0 { info[MPMediaItemPropertyPlaybackDuration] = Double(card.place.durationMs) / 1_000 }
    if let artwork { info[MPMediaItemPropertyArtwork] = artwork }
    return info
  }

  /// macOS asks for the picture on a thread of its own.
  private nonisolated static func artwork(_ image: CGImage) -> MPMediaItemArtwork {
    let size = NSSize(width: image.width, height: image.height)
    return MPMediaItemArtwork(boundsSize: size) { _ in NSImage(cgImage: image, size: size) }
  }
}

extension MediaCenter.System {
  /// The real one. macOS sends the keys whenever this app was the last one to play.
  static var mac: Self {
    Self { info, state in
      MPNowPlayingInfoCenter.default().nowPlayingInfo = info
      MPNowPlayingInfoCenter.default().playbackState = state
    } listen: { command, pressed in
      if let command = Self.command(command) { listen(to: command, pressed) }
    } enable: { command, works in
      Self.command(command)?.isEnabled = works
    }
  }

  private static func command(_ path: MediaCenter.Command) -> MPRemoteCommand? {
    MPRemoteCommandCenter.shared()[keyPath: path] as? MPRemoteCommand
  }

  /// macOS does not promise a thread.
  private nonisolated static func listen(to command: MPRemoteCommand, _ pressed: @escaping @MainActor (Double?) -> Void)
  {
    command.addTarget { event in
      let seconds = (event as? MPChangePlaybackPositionCommandEvent)?.positionTime
      Task { @MainActor in pressed(seconds) }
      return .success
    }
  }
}
