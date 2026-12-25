import SegnoClient
import SwiftUI

/// The window once Segno is there: the backdrop, the toolbar, and the pages.
struct LibraryView: View {
  nonisolated static let least = CGSize(width: 600, height: 600)
  /// In a narrower page the toolbar's sections are symbols.
  nonisolated static let wordsFit: CGFloat = 760

  /// By then the toolbar has the queue's items.
  nonisolated static let toolbarComes: Duration = .seconds(1)

  let music: Music
  @Bindable var navigation: LibraryNavigation
  @Bindable var search: LibrarySearch
  @Bindable var queueColumn: QueueColumn
  let nowPlaying: NowPlaying
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.colorSchemeContrast) private var contrast
  @FocusState private var searchIsFocused: Bool
  @State private var isNarrow = false
  /// The page's part of the toolbar comes after the queue's. The other way round, AppKit finds no room for the queue's items
  /// beside an open search field: they go into », and Show Queue stays there.
  @State private var hasQueueItems = false
  /// Only its steps, so that a window that is resized draws this again only at one of them.
  @State private var playingLayout = NowPlayingToolbarLayout(width: 1_280)
  @State private var widths = PageColumn.Widths()

  var body: some View {
    let isPlaying = nowPlaying.isShown
    ZStack {
      // The queue column lies over the window, as something to keep clear of.
      Backdrop().onGeometryChange(for: CGFloat.self) {
        $0.size.width + $0.safeAreaInsets.leading + $0.safeAreaInsets.trailing
      } action: {
        if $0 > 0 { widths.window = $0 }
      }
      RestingFocus().frame(width: 0, height: 0)
      PlayingFollower()
      PageColumn(widths: widths)
        .onGeometryChange(for: Bool.self) {
          $0.size.width < Self.wordsFit
        } action: {
          isNarrow = $0
        }
        .onGeometryChange(for: NowPlayingToolbarLayout.self) {
          NowPlayingToolbarLayout(width: $0.size.width)
        } action: {
          playingLayout = $0
        }
        .toolbar {
          if hasQueueItems {
            ToolbarItemGroup(placement: .navigation) { HistoryButtons() }
            // What is not shown is hidden and not left out. With the search field open, the toolbar would keep the layout it
            // had, and the queue's items would stay in ».
            ToolbarItem(placement: .principal) {
              // Beside the queue there is room for the words in every page.
              SectionSwitch(isCompact: isPlaying ? playingLayout.sections != .words : isNarrow && !queueColumn.isShown)
            }
            .hidden(isPlaying && playingLayout.sections == .none)
            ToolbarSpacer(.flexible).hidden(!isPlaying)
            ToolbarItem { NowPlayingOutput(layout: playingLayout) }.hidden(!isPlaying)
          }
        }
    }
    // Its part of the toolbar stays when it is closed.
    .inspector(isPresented: queueIsVisible) {
      QueueColumnView()
        .toolbar {
          ToolbarSpacer(.flexible)
          ToolbarItemGroup {
            DJButton(showsName: !isPlaying || playingLayout.showsNames)
            QueuesButton()
            QueueColumnButton()
          }
        }
        .inspectorColumnWidth(min: QueueColumnView.least, ideal: QueueColumnView.least, max: QueueColumnView.most)
    }
    .onReceive(NotificationCenter.default.publisher(for: NSToolbar.willAddItemNotification).receive(on: RunLoop.main)) {
      _ in if !hasQueueItems { hasQueueItems = true }
    }
    // Should AppKit ever not say so, a toolbar that is laid out badly is better than half of one.
    .task {
      do { try await music.wait(Self.toolbarComes) } catch { return }
      hasQueueItems = true
    }
    .sheet(item: $queueColumn.saves) { SaveQueueSheet(queue: $0) }
    .alert(
      "Delete “\(navigation.playlistToDelete?.name ?? "")”?", isPresented: $navigation.asksToDelete,
      presenting: navigation.playlistToDelete
    ) { playlist in
      // Chosen on purpose, so it is what Return does, and not red (design guide §8).
      Button("Delete") { Task { await music.delete(playlist, navigation) } }.keyboardShortcut(.defaultAction)
      Button("Cancel", role: .cancel) {}
    } message: { _ in
      Text("The playlist disappears on all your devices. Its songs stay in the library.")
    }
    .searchable(text: $search.query, placement: .toolbar, prompt: "Search")
    .searchFocused($searchIsFocused)
    .onSubmit(of: .search) { search.submit() }
    .onChange(of: search.focusRequests) { searchIsFocused = true }
    .onChange(of: searchIsFocused) { search.fieldIsFocused = searchIsFocused }
    .onChange(of: search.query) { search.queryChanged(navigation) }
    .onChange(of: navigation.path) { search.pathChanged(navigation) }
    .onChange(of: navigation.root) {
      search.rootChanged(navigation)
      if navigation.root != .search { searchIsFocused = false }
    }
    .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
      music.refresh()
    }
    .onChange(of: reduceMotion, initial: true) { music.theme.isStill = reduceMotion }
    .onChange(of: contrast, initial: true) { music.theme.isHighContrast = contrast == .increased }
    .environment(music)
    .environment(music.theme)
    .environment(navigation)
    .environment(search)
    .environment(queueColumn)
    .environment(nowPlaying)
  }

  /// Now Playing sets it aside. That is not the user's choice.
  private var queueIsVisible: Binding<Bool> {
    Binding(get: { queueColumn.isVisible }, set: { if !nowPlaying.isShown { queueColumn.isShown = $0 } })
  }
}

/// The pages with the capsule, and Now Playing over them.
///
/// When the queue column steps aside for it, every frame has another width. Neither is laid out for that: the pages keep the
/// width they had until Now Playing has faded out, and Now Playing always has the window's.
private struct PageColumn: View {
  @MainActor @Observable
  final class Widths {
    var window: CGFloat = 1_280
    @ObservationIgnored var column: CGFloat = 0
    /// From before Now Playing.
    @ObservationIgnored var pages: CGFloat = 0
  }

  @Environment(LibraryNavigation.self) private var navigation
  @Environment(NowPlaying.self) private var nowPlaying
  let widths: Widths

  var body: some View {
    @Bindable var navigation = navigation
    let isPlaying = nowPlaying.isShown
    ZStack(alignment: .bottom) {
      NavigationStack(path: $navigation.stackPath) {
        RootPage(section: navigation.root)
          .modifier(PageFrame(page: nil))
          .id(navigation.rootToken)
          .navigationDestination(for: LibraryRoute.self) { route in
            RoutePage(route: route).modifier(PageFrame(page: route))
          }
      }
      .safeAreaBar(edge: .top, spacing: 0) { VersionStrip() }
      .safeAreaBar(edge: .bottom) { PlayerCapsule() }
      .scrollEdgeEffectStyle(.soft, for: .bottom)
      .opacity(isPlaying ? 0 : 1)
      // The side that comes takes clicks at once.
      .allowsHitTesting(!isPlaying)
      .accessibilityHidden(isPlaying)
      .modifier(FixedWidth(width: nowPlaying.coversPage && widths.pages > 0 ? widths.pages : nil))
      if nowPlaying.coversPage {
        NowPlayingPage()
          .opacity(isPlaying ? 1 : 0)
          .allowsHitTesting(isPlaying)
          .accessibilityHidden(!isPlaying)
          .modifier(FixedWidth(width: widths.window))
          .transition(.opacity)
      }
      PlayerNotices()
    }
    .onGeometryChange(for: CGFloat.self) {
      $0.size.width
    } action: { width in
      guard width > 0 else { return }
      widths.column = width
      if !nowPlaying.coversPage { widths.pages = width }
    }
    .onChange(of: nowPlaying.coversPage) { if !nowPlaying.coversPage { widths.pages = widths.column } }
  }

  /// From the column's left edge, whatever its width. What goes beyond its sides is cut, but not what lies under the toolbar.
  private struct FixedWidth: ViewModifier {
    /// Nil: the column's.
    let width: CGFloat?

    func body(content: Content) -> some View {
      content
        .frame(width: width, alignment: .leading)
        .frame(minWidth: 0, idealWidth: 0, maxWidth: .infinity, alignment: .leading)
        .clipShape(Sides())
    }
  }

  private struct Sides: Shape {
    func path(in rect: CGRect) -> Path { Path(rect.insetBy(dx: 0, dy: -rect.height)) }
  }
}

/// Tells Now Playing what it goes by, and the core whose colour is wanted. A view of its own, because it is drawn again
/// whenever the live queue changes.
struct PlayingFollower: View {
  @Environment(Music.self) private var music
  @Environment(NowPlaying.self) private var nowPlaying

  var body: some View {
    let now = music.now
    let center = NotificationCenter.default
    ZStack {
      InputWatch { nowPlaying.touched() }
      if nowPlaying.isShown { EscapeWatch { nowPlaying.escape() } }
      WindowFinder { nowPlaying.window = $0 }
    }
    .frame(width: 0, height: 0)
    .onChange(of: now != nil, initial: true) { nowPlaying.follow(hasSong: now != nil) }
    .onChange(of: music.showsPause, initial: true) { nowPlaying.follow(plays: music.showsPause) }
    .onChange(of: nowPlaying.isShown, initial: true) { music.showing(nowPlaying: nowPlaying.isShown) }
    // Its cover is there when it opens.
    .task(id: now?.cover?.id) { if let cover = now?.cover { _ = try? await music.covers.image(cover, .full) } }
    // So are the next album's cover and backdrop, so that all changes in one fade when the album starts.
    .task(id: music.nextCover?.id) {
      guard let cover = music.nextCover else { return }
      _ = try? await music.covers.image(cover, .full)
      await music.theme.prepare(cover)
    }
    .onAppear { nowPlaying.follow(isActive: NSApp.isActive) }
    .onReceive(center.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
      nowPlaying.follow(isActive: true)
    }
    .onReceive(center.publisher(for: NSApplication.didResignActiveNotification)) { _ in
      nowPlaying.follow(isActive: false)
    }
    .onReceive(center.publisher(for: NSMenu.didBeginTrackingNotification)) { _ in nowPlaying.menuIsOpen = true }
    .onReceive(center.publisher(for: NSMenu.didEndTrackingNotification)) { _ in nowPlaying.menuIsOpen = false }
    .onDisappear { nowPlaying.leave() }
  }
}

private struct RootPage: View {
  let section: LibrarySection

  var body: some View {
    switch section {
    case .home: HomePage()
    case .albums: AlbumsPage()
    case .artists: ArtistsPage()
    case .search: SearchPage(scope: .all)
    }
  }
}

private struct RoutePage: View {
  let route: LibraryRoute

  var body: some View {
    switch route {
    // Another album in the place of this one is another page.
    case .album(let stub): AlbumPageView(stub: stub).id(stub.id)
    case .artist(let stub): ArtistPageView(stub: stub).id(stub.id)
    case .playlist(let stub): PlaylistPageView(stub: stub).id(stub.id)
    case .searchAll(let scope): SearchPage(scope: scope).id(scope)
    }
  }
}

/// What every page has around it: its place under the toolbar, whether it is in front, and how it arrives.
private struct PageFrame: ViewModifier {
  @Environment(LibraryNavigation.self) private var navigation
  /// Nil for the root.
  let page: LibraryRoute?

  func body(content: Content) -> some View {
    content
      .navigationBarBackButtonHidden()
      .safeAreaPadding(.top, PageMetrics.top)
      .modifier(PageArrival(page: page))
      .environment(\.isInFront, navigation.path.last == page)
  }
}

/// The page that a step shows moves to its place and fades in. The old one has gone at once. A newer
/// step drops the movement. Key frames, so that each arrival starts at its own beginning and not at what was drawn before.
private struct PageArrival: ViewModifier {
  /// A page that is made again long after its step has arrived already.
  private static let fresh: Duration = .seconds(1)

  @Environment(LibraryNavigation.self) private var navigation
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  let page: LibraryRoute?
  @State private var arrival: Taken?

  private struct Taken: Equatable {
    let step: Int
    let motion: PageMotion?
  }

  func body(content: Content) -> some View {
    let motion = arrival?.motion
    content
      .keyframeAnimator(initialValue: pending == nil ? 1.0 : 0.0, trigger: arrival) { content, progress in
        content.offset(x: (1 - progress) * (motion?.offset ?? 0)).opacity(progress)
      } keyframes: { _ in
        MoveKeyframe(motion == nil ? 1.0 : 0.0)
        LinearKeyframe(1.0, duration: motion?.seconds ?? 0.001, timingCurve: .easeOut)
      }
      .onChange(of: navigation.lastStep?.id, initial: true) {
        guard let step, step.id != arrival?.step else { return }
        arrival = Taken(step: step.id, motion: pending)
      }
  }

  /// The last step, if it leads here.
  private var step: PageStep? { navigation.lastStep.flatMap { $0.destination == page ? $0 : nil } }

  private var pending: PageMotion? {
    guard let step, step.id != arrival?.step, step.time.duration(to: .now) < Self.fresh else { return nil }
    return step.arrival(reduceMotion: reduceMotion)
  }
}

private struct HistoryButtons: View {
  @Environment(LibraryNavigation.self) private var navigation
  @Environment(NowPlaying.self) private var nowPlaying

  var body: some View {
    button(nowPlaying.isShown ? "Close Now Playing" : "Back", "chevron.left") { navigation.back() }.disabled(
      !navigation.canGoBack)
    button("Forward", "chevron.right") { navigation.forward() }.disabled(!navigation.canGoForward)
  }

  private func button(_ title: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
    Button(action: action) {
      Label {
        Text(title)
      } icon: {
        Image(systemName: symbol).toolbarSymbol()
      }
    }
    .help(title)
  }
}

/// Home, Artists, Albums. The section a page was opened from stays lit; none is in Search and in Now Playing.
private struct SectionSwitch: View {
  @Environment(LibraryNavigation.self) private var navigation
  @Environment(NowPlaying.self) private var nowPlaying
  let isCompact: Bool

  var body: some View {
    // The toolbar item's own view stays. Words and symbols are two controls: one that changed would keep both.
    ZStack {
      Picker("Section", selection: selection) {
        ForEach(LibrarySection.switchable) { section in
          Group {
            if isCompact {
              Image(nsImage: Self.symbol(section)).accessibilityLabel(section.title)
            } else {
              Text(section.title)
            }
          }
          .help(section.title)
          .tag(Optional(section))
        }
      }
      .pickerStyle(.segmented)
      .fixedSize()
      .id(isCompact)
    }
  }

  /// As `toolbarSymbol`, which a segmented control ignores: it draws its images itself.
  private static func symbol(_ section: LibrarySection) -> NSImage {
    let look = NSImage.SymbolConfiguration(pointSize: NSFont.systemFontSize, weight: .light, scale: .medium)
    return NSImage(systemSymbolName: section.systemImage, accessibilityDescription: section.title)?
      .withSymbolConfiguration(look) ?? NSImage()
  }

  private var selection: Binding<LibrarySection?> {
    Binding(
      get: { navigation.root == .search || nowPlaying.isShown ? nil : navigation.root },
      set: { if let section = $0 { navigation.select(section) } })
  }
}

/// Where the keyboard rests while no view has it. Otherwise, with keyboard navigation on, the window gives it to its first
/// control, and the section switch gets a ring nobody asked for. An AppKit view, because SwiftUI has no such place.
private struct RestingFocus: NSViewRepresentable {
  func makeNSView(context: Context) -> NSView { RestingView() }

  func updateNSView(_ view: NSView, context: Context) {}

  private final class RestingView: NSView {
    override var acceptsFirstResponder: Bool { true }
    /// The Tab key passes it by.
    override var canBecomeKeyView: Bool { false }

    override func viewDidMoveToWindow() {
      super.viewDidMoveToWindow()
      window?.initialFirstResponder = self
      if window?.firstResponder === window { window?.makeFirstResponder(self) }
    }
  }
}
