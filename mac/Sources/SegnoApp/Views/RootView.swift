import SwiftUI

struct RootView: View {
  @Environment(\.openWindow) private var openWindow
  let model: AppModel
  @State private var width: CGFloat = 0
  /// The least width has the queue column in it.
  @State private var queueCounts = false

  var body: some View {
    Group {
      switch model.screen {
      case .waiting: ProgressView()
      case .signIn: SignInPage(model: model).frame(maxWidth: .infinity, maxHeight: .infinity).background { FirstGlow() }
      case .music(let music):
        Group {
          if music.isConnected {
            LibraryView(
              music: music, navigation: model.navigation, search: model.search, queueColumn: model.queueColumn,
              nowPlaying: model.nowPlaying)
          } else {
            ConnectionPage(model: model, music: music)
              .frame(maxWidth: .infinity, maxHeight: .infinity).background { FirstGlow() }
          }
        }
        .modifier(SaysVersions(versions: music.versions))
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .onGeometryChange(for: CGFloat.self) {
      $0.size.width + $0.safeAreaInsets.leading + $0.safeAreaInsets.trailing
    } action: {
      width = $0
    }
    .frame(minWidth: leastWidth, minHeight: LibraryView.least.height)
    // Decided once: the width that follows from it must not change it again.
    .onChange(of: showsQueue, initial: true) { queueCounts = showsQueue && width < Self.leastWithQueue }
    .task(id: showsQueue) {
      if showsQueue, (try? await Task.sleep(for: Self.queueComes)) != nil { queueCounts = true }
    }
    // One surface from edge to edge: the toolbar draws nothing of its own, and what scrolls under it fades out softly.
    .toolbar(removing: .title)
    .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
    .containerBackground(Color.windowBase, for: .window)
    .scrollEdgeEffectStyle(.soft, for: .vertical)
    .preferredColorScheme(.dark)
    .background { WindowFinder { $0.map(model.window.found) }.frame(width: 0, height: 0) }
    .onAppear { model.window.open = { [openWindow] in openWindow(id: DesktopApp.window) } }
  }

  /// The system's animation takes 0.3 seconds.
  private static let queueComes: Duration = .seconds(0.5)

  private var showsQueue: Bool { model.music?.isConnected == true && model.queueColumn.isVisible }

  private static let leastWithQueue = LibraryView.least.width + QueueColumnView.least

  /// The column does not take its room from the page. Where the window is wide enough already, the least width follows only
  /// when the column is in: with both at once, macOS opens it beyond the window's edge and then puts it in its place.
  private var leastWidth: CGFloat { showsQueue && queueCounts ? Self.leastWithQueue : LibraryView.least.width }
}

struct SignOutButton: View {
  let model: AppModel

  var body: some View {
    Button("Sign Out") {
      Task { await model.signOut() }
    }
    .disabled(model.music == nil)
  }
}
