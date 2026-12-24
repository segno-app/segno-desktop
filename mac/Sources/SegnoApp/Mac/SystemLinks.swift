import AppKit

/// What this Mac tells the app, and the app this Mac: sleep, the sound output and Now Playing.
@MainActor
final class SystemLinks {
  private let model: AppModel
  private let sleep: SleepWatch
  private var output: OutputWatch?
  private var mediaCenter: MediaCenter?

  /// `sound` and `nowPlaying` are made only when they are used: a silent run has no output, and must not take the media
  /// keys from the app that the user listens to (REQ-MAC-02).
  init(
    _ model: AppModel, workspace: NotificationCenter = NSWorkspace.shared.notificationCenter,
    sound: @autoclosure () -> OutputWatch.System = .mac, nowPlaying: @autoclosure () -> MediaCenter.System = .mac
  ) {
    self.model = model
    sleep = SleepWatch(workspace) { [model] in
      model.music?.sleep()
    } woke: { [model] in
      model.music?.woke()
    }
    guard !model.names.isSilent else { return }
    output = OutputWatch(sound()) { [model] in model.music?.pauseHere() }
    mediaCenter = MediaCenter(model, system: nowPlaying())
  }

  /// The app quits. What is returned blocks until Segno has the last words.
  func quit() -> @Sendable () -> Void {
    mediaCenter?.end()
    return model.quit()
  }
}
