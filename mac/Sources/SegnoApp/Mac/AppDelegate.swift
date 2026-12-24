import AppKit

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
  let model: AppModel
  private var network: NetworkWatch?
  private var links: SystemLinks?
  private var watches: [Any] = []
  private var terminated: (any DispatchSourceSignal)?
  private var quits = false

  override convenience init() { self.init(AppModel(names: .this, settings: .standard)) }

  init(_ model: AppModel) {
    self.model = model
    super.init()
  }

  func applicationWillFinishLaunching(_ notification: Notification) {
    NSWindow.allowsAutomaticWindowTabbing = false
    // No place in the Dock and never in front.
    if model.names.isSilent { NSApp.setActivationPolicy(.accessory) }
  }

  func applicationDidFinishLaunching(_ notification: Notification) {
    if model.names.isSilent { hideWindows() }
    if let folder = model.names.testSetting("SEGNO_APP_PICTURES") {
      TestPictures(folder: URL(filePath: folder), model: model).watch()
    }
    quitWhenTerminated()
    network = NetworkWatch { [model] in model.music?.woke() }
    links = SystemLinks(model)
    // "Today" and "3 days ago" are another day's now.
    watch(.default, .NSCalendarDayChanged) { [model] in model.music?.refresh() }
    HistoryStep.watch(model.navigation).map { watches.append($0) }
    Task { await begin() }
  }

  private func watch(
    _ center: NotificationCenter, _ name: Notification.Name, _ act: @escaping @MainActor @Sendable () -> Void
  ) {
    watches.append(center.addObserver(forName: name, object: nil, queue: .main) { _ in MainActor.assumeIsolated(act) })
  }

  /// The music goes on without the window (REQ-MAC-06).
  func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

  /// A click in the Dock, or a second start (`SingleInstance`).
  func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
    Log.note("asked to show its window")
    return model.window.reopens(hasVisibleWindows: flag)
  }

  private func begin() async {
    do {
      guard let test = try model.names.testSignIn() else { return await model.begin() }
      await model.signIn(
        server: test.address, user: test.user, password: test.password,
        keep: model.names.testSetting("SEGNO_APP_KEEP") != nil)
    } catch {
      Log.failed("the password file", error)
    }
  }

  /// The user of this Mac sees nothing of a silent run.
  private func hideWindows() {
    for window in NSApp.windows {
      window.alphaValue = 0
      window.ignoresMouseEvents = true
      window.orderBack(nil)
    }
  }

  /// `kill` quits as ⌘Q does, so a run by a script also gives back what it holds.
  private func quitWhenTerminated() {
    signal(SIGTERM, SIG_IGN)
    let source = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
    source.setEventHandler { onMainLoop { NSApp.terminate(nil) } }
    source.resume()
    terminated = source
  }

  /// Also when the user logs out or shuts down (REQ-DSK-04, REQ-DSK-10).
  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    guard !quits else { return .terminateLater }
    quits = true
    Start.instance?.ends()
    for window in NSApp.windows { window.orderOut(nil) }
    let lastWords = links?.quit() ?? model.quit()
    DispatchQueue.global(qos: .userInitiated).async {
      lastWords()
      Log.note("quits")
      onMainLoop { NSApp.reply(toApplicationShouldTerminate: true) }
    }
    return .terminateLater
  }
}

/// While macOS waits for the reply above, a quit that came through the main queue would keep that queue busy, and
/// nothing on it would run. The run loop goes on.
private func onMainLoop(_ work: @escaping @MainActor @Sendable () -> Void) {
  let modes = [CFRunLoopMode.commonModes.rawValue, RunLoop.Mode.modalPanel.rawValue as CFString] as CFArray
  CFRunLoopPerformBlock(CFRunLoopGetMain(), modes) { MainActor.assumeIsolated(work) }
  CFRunLoopWakeUp(CFRunLoopGetMain())
}
