import SegnoClient
import SwiftUI

// What every library page does: it says its colour, reads itself, and measures its width.

extension EnvironmentValues {
  /// The page the user sees, not one beneath it. Only this one reads and has the colour.
  @Entry var isInFront = false
}

extension View {
  /// The page's colour, whenever it is in front (REQ-COL-01).
  func shows(_ colour: Showing) -> some View {
    modifier(ShowsColour(colour: colour))
  }

  /// Keeps a page up to date: read when it comes to the front, and again after a change, behind what it shows (REQ-BRW-09).
  /// News do not end a read on its way: another one follows it. What the user asks for (⌘R, Try Again) does. A long list
  /// has a `start`, which a page that shows nothing yet gets first (REQ-BRW-10). Nil: it is not known yet what to read.
  func reads<Value>(
    _ place: ReferenceWritableKeyPath<PageMemory, Read<Value>>?,
    start: ((any SegnoCoreProtocol) async throws -> ListStart<Value>)? = nil,
    _ get: @escaping (any SegnoCoreProtocol) async throws -> Value
  ) -> some View {
    modifier(ReadsPage(place: place, start: start, get: get))
  }

  /// The width a page is laid out for, in steps of 8 pt and without a scroll bar that is always there. For the
  /// `ScrollView`: measured on its content it would feed back into itself. The bar's width is AppKit's, because SwiftUI does
  /// not tell it.
  func measuresPageWidth(_ width: Binding<CGFloat>) -> some View {
    modifier(MeasuresPageWidth(width: width))
  }

  /// The content of a page's `ScrollView`. It has no ideal width of its own, or the page would stay as wide as it once was.
  func pageContent(margin: CGFloat) -> some View {
    padding(.horizontal, margin)
      .padding(.bottom, 16 + PageMetrics.bottom)
      .frame(minWidth: 0, idealWidth: 0, maxWidth: .infinity, alignment: .leading)
  }
}

private struct ShowsColour: ViewModifier {
  @Environment(Music.self) private var music
  @Environment(\.isInFront) private var isInFront
  let colour: Showing

  private struct Said: Equatable {
    let isInFront: Bool
    let colour: Showing
  }

  func body(content: Content) -> some View {
    content.onChange(of: Said(isInFront: isInFront, colour: colour), initial: true) { _, now in
      if now.isInFront { music.showing(now.colour) }
    }
  }
}

/// How long a page waits before it reads again what it shows (REQ-BRW-09). Segno's news come in bursts: one read after
/// they settle. Not for a page that just came to the front, and not for what the user asked for.
@MainActor
func settling(_ music: Music, arrives: Bool) -> Duration {
  !arrives && music.changes != music.refreshed ? .milliseconds(1_500) : .zero
}

/// How long after the rest of a long list failed it is asked for again (REQ-BRW-10).
let restAgain = Duration.seconds(5)

private struct ReadsPage<Value>: ViewModifier {

  @Environment(Music.self) private var music
  @Environment(\.isInFront) private var isInFront
  let place: ReferenceWritableKeyPath<PageMemory, Read<Value>>?
  let start: ((any SegnoCoreProtocol) async throws -> ListStart<Value>)?
  let get: (any SegnoCoreProtocol) async throws -> Value
  /// What the page showed when it was last in front. Coming there, it does not wait: its news are old.
  @State private var shown: ReferenceWritableKeyPath<PageMemory, Read<Value>>?
  /// A read is on its way. News leave it alone, the user's wish does not.
  @State private var isReading = false
  /// Grows when the page has to look again whether there is something to read.
  @State private var turn = 0

  private struct Reason: Equatable {
    let place: ReferenceWritableKeyPath<PageMemory, Read<Value>>?
    let isInFront: Bool
    let turn: Int
  }

  func body(content: Content) -> some View {
    content
      .onChange(of: [music.changes, music.refreshed]) { old, new in
        if !isReading || old[1] != new[1] { turn += 1 }
      }
      .task(id: Reason(place: place, isInFront: isInFront, turn: turn)) {
        isReading = false
        let arrives = shown != place
        shown = isInFront ? place : nil
        guard isInFront, let place else { return }
        let has = music.pages[keyPath: place]
        guard has.change != music.changes else { return }
        let pause = settling(music, arrives: arrives)
        if has.value != nil, pause > .zero {
          do { try await music.wait(pause) } catch { return }
        }
        let asked = music.changes
        isReading = true
        await music.read(place, start: start, get)
        // Still the beginning: the rest failed.
        while !Task.isCancelled, music.pages[keyPath: place].isStart {
          isReading = false
          do { try await music.wait(restAgain) } catch { return }
          isReading = true
          await music.read(place, get)
        }
        // A cancelled task leaves the state to the one that took its place.
        guard !Task.isCancelled else { return }
        isReading = false
        if music.changes != asked { turn += 1 }
      }
  }
}

/// The last width of the page column, which the next page starts from.
@MainActor
enum PageWidth {
  static var last: CGFloat = 1_280
}

private struct MeasuresPageWidth: ViewModifier {
  @Binding var width: CGFloat
  @State private var outer: CGFloat = 0
  @State private var scroller = NSScroller.preferredScrollerStyle

  func body(content: Content) -> some View {
    content
      .frame(minWidth: 0, idealWidth: 0, maxWidth: .infinity)
      .onGeometryChange(for: CGFloat.self) {
        $0.size.width
      } action: {
        outer = $0
      }
      .onReceive(NotificationCenter.default.publisher(for: NSScroller.preferredScrollerStyleDidChangeNotification)) {
        _ in scroller = NSScroller.preferredScrollerStyle
      }
      .onChange(of: outer, initial: true) { update() }
      .onChange(of: scroller) { update() }
  }

  private func update() {
    let bar = scroller == .legacy ? NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy) : 0
    let new = ((outer - bar) / 8).rounded(.down) * 8
    guard new > 0, new != width else { return }
    width = new
    PageWidth.last = new
  }
}

/// Nothing to draw yet. The ring comes after half a second, so a quick answer never flashes one.
struct LoadingView: View {
  @State private var isShown = false

  var body: some View {
    ProgressView()
      .opacity(isShown ? 1 : 0)
      .frame(maxWidth: .infinity, minHeight: 240)
      .task {
        do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
        isShown = true
      }
  }
}

/// A page that could not be read.
struct FailureView: View {
  @Environment(Music.self) private var music
  let title: String
  let message: String

  var body: some View {
    ContentUnavailableView {
      Label(title, systemImage: "exclamationmark.triangle")
    } description: {
      Text(message)
    } actions: {
      Button("Try Again", action: music.refresh)
    }
  }
}
