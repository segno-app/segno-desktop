import SwiftUI

@main
@MainActor
enum Start {
  private(set) static var instance: SingleInstance?

  /// Only the one app that runs gets as far as a window.
  static func main() {
    let names = Names.this
    do {
      switch try SingleInstance.take(names.dataFolder.appending(path: "running")) {
      case .none(let instance): self.instance = instance
      case .running(let process): return SingleInstance.show(process, silent: names.isSilent)
      case .stuck: return
      }
      Log.start(names)
    } catch {
      // The app can still run, and say so.
      Log.start(names)
      Log.failed("the lock", error)
    }
    logErrors()
    if names.isSilent { Tokens.neverAsk() }
    // Text without AppKit's smoothing, as the design has it. What the user has set wins.
    UserDefaults.standard.register(defaults: ["AppleFontSmoothing": 0])
    DesktopApp.main()
  }

  /// REQ-QLT-03. After a trap in Swift there is only macOS's own report, so the next start says where it is.
  private static func logErrors() {
    if instance?.lastRunBroke == true {
      Log.note("the last run broke off: see ~/Library/Logs/DiagnosticReports")
    }
    NSSetUncaughtExceptionHandler { error in
      Log.note("unexpected: \(error.name.rawValue): \(error.reason ?? "") \(error.callStackSymbols)")
    }
  }
}

struct DesktopApp: App {
  static let window = "main"

  @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

  var body: some Scene {
    WindowGroup(Names.this.app, id: Self.window) {
      RootView(model: delegate.model)
    }
    .defaultSize(width: 1_280, height: 820)
    .windowToolbarStyle(.unified)
    .commands {
      AppCommands(model: delegate.model)
      LibraryCommands(model: delegate.model)
      PlaybackCommands(model: delegate.model)
      QueueCommands(model: delegate.model)
    }
  }
}
