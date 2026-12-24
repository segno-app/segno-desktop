import SegnoClient
import SwiftUI

// What the page of an album has in common with those of an artist and a playlist.

/// The picture's column at the leading edge, the header over the list beside it.
struct DetailPage<Side: View, Header: View, Content: View>: View {
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  let title: String
  var kind = DetailLayout.Kind.album
  @ViewBuilder let side: (DetailLayout) -> Side
  @ViewBuilder let header: (DetailLayout) -> Header
  @ViewBuilder let content: (DetailLayout) -> Content
  @State private var size = DetailLayout.lastSize
  @AppStorage(DetailsBox.isOpenKey) private var detailsAreOpen = true

  var body: some View {
    let layout = DetailLayout(size: size, title: title, kind: kind, detailsAreOpen: detailsAreOpen)
    HStack(alignment: .top, spacing: 0) {
      // With many facts in a low window it has more than fits. The bar of a mouse stands in the margin.
      ScrollView {
        side(layout)
          .frame(width: layout.cover, alignment: .leading)
          .padding(.leading, layout.margin)
          .padding(.bottom, PageMetrics.bottom)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      .scrollBounceBehavior(.basedOnSize)
      // The cover's shadow goes beyond it.
      .scrollClipDisabled()
      .frame(width: layout.cover + 2 * layout.margin - 4)
      .padding(.trailing, 4)
      VStack(alignment: .leading, spacing: 18 - DetailList.topInset) {
        header(layout).padding(.trailing, layout.margin)
        content(layout)
      }
    }
    // The page column's size, never that of a layout which is still too wide for it.
    .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity, alignment: .topLeading)
    // Details folds with an animation, by its triangle too, and the picture grows with it.
    .transaction { if reduceMotion { $0.animation = nil } }
    .onGeometryChange(for: CGSize.self) {
      DetailLayout.stepped($0.size)
    } action: { new in
      guard new.width > 0, new.height > 0 else { return }
      size = new
      DetailLayout.lastSize = new
    }
  }
}

/// What a `List` in the sidebar style keeps free by itself.
enum DetailList {
  static let sideInset: CGFloat = 14
  static let topInset: CGFloat = 11
}

/// The measures of a detail page, from its size in steps, so a resize lays it out again only at a step.
struct DetailLayout: Equatable {
  /// What the page is of: the title's size and the room under the picture differ.
  enum Kind {
    case album, artist, playlist

    var titleSize: CGFloat {
      switch self {
      case .album: 40
      case .artist: 44
      case .playlist: 30
      }
    }

    /// The room for Details under an album's or an artist's picture, and for the owner under a playlist's. Open it fits
    /// seven rows, and more scrolls. It does not go by the facts: they come after the page is there, and the picture would
    /// jump.
    func belowPicture(detailsAreOpen: Bool) -> CGFloat {
      self != .playlist && detailsAreOpen ? 244 : 88
    }
  }

  private static let step: CGFloat = 8
  /// The next detail page starts from it, so its first frame is right.
  @MainActor static var lastSize = CGSize(width: 1_280, height: 760)

  let margin: CGFloat
  let cover: CGFloat
  let textWidth: CGFloat
  let titleSize: CGFloat
  let titleLines: Int

  static func stepped(_ size: CGSize) -> CGSize {
    func stepped(_ side: CGFloat) -> CGFloat { (side / step).rounded(.down) * step }
    return CGSize(width: stepped(size.width), height: stepped(size.height))
  }

  init(size: CGSize, title: String, kind: Kind = .album, detailsAreOpen: Bool = true) {
    margin = PageMetrics.margin(width: size.width)
    let room = size.height - kind.belowPicture(detailsAreOpen: detailsAreOpen)
    let exact = min(max(min(0.42 * (size.width - 2 * margin), room), 210), 400)
    cover = exact == 400 ? exact : max((exact / Self.step).rounded(.down) * Self.step, 210)
    textWidth = max(size.width - cover - 3 * margin, 120)
    let size = kind.titleSize
    if kind == .playlist {
      (titleSize, titleLines) = Self.wrappedTitle(title, base: size, width: textWidth)
      return
    }
    // One line, smaller to stay on one, then two lines at 28.
    let least: CGFloat = 28
    let full = Self.titleWidth(title, size: size)
    if full <= textWidth {
      (titleSize, titleLines) = (size, 1)
    } else if full * least / size <= textWidth {
      (titleSize, titleLines) = ((size * textWidth / full).rounded(.down), 1)
    } else {
      (titleSize, titleLines) = (least, 2)
    }
  }

  /// The largest size from `base` down to 22, in steps of 2, at which the title wraps to three lines at most, and its
  /// line count; 22 and three lines, cut off, when even that is too long.
  static func wrappedTitle(_ title: String, base: CGFloat, width: CGFloat) -> (CGFloat, Int) {
    var size = base
    while true {
      let lines = lineCount(title, size: size, width: width)
      if lines <= 3 || size <= 22 { return (size, min(lines, 3)) }
      size -= 2
    }
  }

  private static func lineCount(_ title: String, size: CGFloat, width: CGFloat) -> Int {
    let look = titleLook(size: size)
    let height = (title as NSString).boundingRect(
      with: CGSize(width: width - 2, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin],
      attributes: look
    ).height
    // AppKit's line height, which SwiftUI lays a line out at.
    let line = NSLayoutManager().defaultLineHeight(for: NSFont.systemFont(ofSize: size, weight: .bold))
    return max(1, Int((height / line).rounded()))
  }

  static let titleTracking: CGFloat = -0.015

  /// As `DetailTitle` draws it.
  private static func titleLook(size: CGFloat) -> [NSAttributedString.Key: Any] {
    [.font: NSFont.systemFont(ofSize: size, weight: .bold), .kern: titleTracking * size]
  }

  static func titleWidth(_ title: String, size: CGFloat) -> CGFloat {
    (title as NSString).size(withAttributes: titleLook(size: size)).width.rounded(.up) + 2
  }
}

struct DetailTitle: View {
  let text: String
  let layout: DetailLayout

  var body: some View {
    Text(text)
      .font(.system(size: layout.titleSize, weight: .bold))
      .tracking(DetailLayout.titleTracking * layout.titleSize)
      .foregroundStyle(Ink.primary)
      .lineLimit(layout.titleLines)
      .fixedSize(horizontal: false, vertical: true)
      .accessibilityAddTraits(.isHeader)
  }
}

/// ▶ and its other ways to play in one piece of glass. Not `Menu(primaryAction:)`, which draws its own
/// bezel and arrow.
struct PlayButton<Items: View>: View {
  @Environment(Theme.self) private var theme
  let title: String
  /// Where the title leaves something out.
  var spokenTitle: String?
  let glyph: String
  let help: String
  let action: () -> Void
  @ViewBuilder let items: () -> Items

  var body: some View {
    HStack(spacing: 0) {
      Button(action: action) {
        HStack(spacing: 8) {
          Image(systemName: glyph).font(.system(size: 11)).foregroundStyle(theme.fill).frame(width: 11)
          // The room of the widest word that a click turns this one into, so nothing moves.
          ZStack(alignment: .leading) {
            ForEach(["Play", "Pause", "Resume"], id: \.self) { Text($0).hidden() }
            Text(title)
          }
          .font(.system(size: 13, weight: .semibold))
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spokenTitle ?? title)
        .padding(.leading, 13)
        .padding(.trailing, 12)
        .frame(height: PageButton.height)
        .contentShape(Rectangle())
      }
      .help(help)
      Divider().frame(height: 16)
      Menu(content: items) {
        Image(systemName: "chevron.down")
          .font(.system(size: 10, weight: .semibold))
          .foregroundStyle(Ink.secondary)
          .padding(.leading, 8)
          .padding(.trailing, 10)
          .frame(height: PageButton.height)
          .contentShape(Rectangle())
      }
      .menuStyle(.button)
      .menuIndicator(.hidden)
      .fixedSize()
      .help("More ways to play")
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .frame(height: PageButton.height)
    .glassEffect(.regular.interactive(), in: .capsule)
    .fixedSize()
  }
}

/// The measures of the buttons beside a detail page's title.
enum PageButton {
  static let height: CGFloat = 28
  static let gap: CGFloat = 8
}

/// Shuffle beside Play, in the same glass. Without its words they are its tooltip.
struct ShuffleButton: View {
  @Environment(Theme.self) private var theme
  let showsWords: Bool
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      HStack(spacing: 8) {
        Image(systemName: "shuffle").font(.system(size: 11, weight: .semibold)).foregroundStyle(theme.fill)
        if showsWords { Text("Shuffle").font(.system(size: 13, weight: .semibold)) }
      }
      .padding(.horizontal, 13)
      .frame(height: PageButton.height)
      .contentShape(Rectangle())
      .accessibilityElement(children: .ignore)
      .accessibilityLabel("Shuffle")
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .glassEffect(.regular.interactive(), in: .capsule)
    .fixedSize()
    .help(showsWords ? "Play in any order" : "Shuffle")
  }
}

/// The menu of the page's own thing, without glass of its own (design guide §8).
struct MoreButton<Items: View>: View {
  @ViewBuilder let items: () -> Items

  var body: some View {
    Menu(content: items) {
      Label("More Options", systemImage: "ellipsis")
        .labelStyle(.iconOnly)
        .frame(width: PageButton.height, height: PageButton.height)
        .contentShape(Rectangle())
    }
    .menuStyle(.button)
    .buttonStyle(.borderless)
    .menuIndicator(.hidden)
    .fixedSize()
    .help("More Options")
  }
}

/// Play with Shuffle beside it. Where they do not fit, Shuffle shows only its symbol (design guide §12).
struct PlayRow<Play: View>: View {
  let shuffle: () -> Void
  @ViewBuilder let play: () -> Play

  var body: some View {
    ViewThatFits(in: .horizontal) {
      row(showsWords: true)
      row(showsWords: false)
    }
  }

  private func row(showsWords: Bool) -> some View {
    HStack(spacing: PageButton.gap) {
      play()
      ShuffleButton(showsWords: showsWords, action: shuffle)
    }
  }
}

/// Five stars: the pointer shows what a click will set, and a click on the same star clears. A set
/// star is filled and another an outline, so the shape tells them apart in any colour.
struct RatingStars: View {
  @Environment(Theme.self) private var theme
  let rating: UInt8
  var size: CGFloat = 14
  let rate: (UInt8) -> Void
  @State private var pointed: UInt8?

  var body: some View {
    let shown = pointed ?? rating
    HStack(spacing: 3.5) {
      ForEach(UInt8(1)...5, id: \.self) { star in
        Button {
          rate(star == rating ? 0 : star)
          pointed = nil
        } label: {
          Image(systemName: star <= shown ? "star.fill" : "star")
            .font(.system(size: size))
            .foregroundStyle(star <= shown ? theme.fill : Ink.quaternary)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .onHover { inside in
          if inside { pointed = star } else if pointed == star { pointed = nil }
        }
        .accessibilityLabel(counted(star, "star"))
      }
    }
    .help(rating == 0 ? "Rate this album" : "Rated \(rating) of 5; click the same star to clear")
    .accessibilityElement(children: .contain)
    .accessibilityLabel("Rating")
    .accessibilityValue(rating == 0 ? "None" : "\(rating) of 5")
  }
}

/// Under the picture and as wide: the facts of an album or artist, in a box that folds (design guide §8). Open or closed is
/// one setting for all of them.
struct DetailsBox: View {
  static let isOpenKey = "details-are-open"

  @Environment(Music.self) private var music
  @AppStorage(Self.isOpenKey) private var isOpen = true
  let facts: Facts
  /// Where the album was left, while Play offers to resume it.
  var left: ResumePoint?

  var body: some View {
    let stopped = left.flatMap { StoppedRow(point: $0, thisDevice: music.account.deviceID) }
    if stopped != nil || facts != Facts() {
      GroupBox {
        DisclosureGroup(isExpanded: $isOpen) {
          rows(stopped)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.top, 8)
        } label: {
          label
        }
        // With the box's own 5 it is 12.
        .padding(7)
      }
      .background(.white.opacity(0.03), in: .rect(cornerRadius: 12, style: .continuous))
    }
  }

  private var genreWords: String { facts.tags.joined(separator: ", ") }

  /// By itself only the triangle would fold it.
  private var label: some View {
    HStack(spacing: 12) {
      // With the triangle as wide as a label, so the genres stand in the column of the values.
      Text("Details").font(.system(size: 13)).foregroundStyle(Ink.secondary).fixedSize()
        .frame(minWidth: 48, alignment: .leading)
      Text(isOpen ? "" : genreWords)
        .font(.system(size: 12))
        .foregroundStyle(Ink.tertiary)
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
    .contentShape(.rect)
    .onTapGesture { withAnimation { isOpen.toggle() } }
  }

  private func rows(_ stopped: StoppedRow?) -> some View {
    Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 5) {
      if let stopped {
        GridRow {
          label("Stopped")
          stopped
        }
      }
      if !facts.tags.isEmpty {
        GridRow {
          label("Genres")
          // The only one that wraps.
          Text(genreWords)
            .lineLimit(nil)
            .fixedSize(horizontal: false, vertical: true)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityLabel("Genres, \(genreWords)")
            .accessibilityHint("")
        }
      }
      ForEach(facts.rows, id: \.self) { row in
        GridRow {
          label(row.label)
          Text(row.value)
            .monospacedDigit()
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .help(row.value)
            .accessibilityLabel("\(row.label), \(row.value)")
            .accessibilityHint("")
        }
      }
    }
    .font(.system(size: 12))
    .foregroundStyle(Ink.primary)
    .lineLimit(1)
  }

  /// VoiceOver has it with the value: a row of a grid cannot be one element.
  private func label(_ words: String) -> some View {
    Text(words).foregroundStyle(Ink.tertiary).fixedSize().frame(minWidth: 60, alignment: .leading)
      .accessibilityHidden(true)
  }
}

/// Where and when an unfinished album was left: the device's glyph, then "3 days ago".
private struct StoppedRow: View {
  private let point: ResumePoint
  private let device: DeviceBadge?

  /// Nil when neither is known.
  init?(point: ResumePoint, thisDevice: String) {
    device = DeviceBadge(known: point.updatedBy, thisDevice: thisDevice)
    self.point = point
    if device == nil, point.updatedAt == nil { return nil }
  }

  var body: some View {
    // "5 minutes ago" does not stay true.
    TimelineView(.everyMinute) { context in
      let time = AlbumFacts.left(point, now: context.date)
      HStack(spacing: 6) {
        if let device { Image(systemName: device.glyph).help(device.name) }
        if let words = time ?? device?.name { Text(words) }
      }
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(["Stopped", time, device?.name].compactMap(\.self).joined(separator: ", "))
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}

/// Over the songs of a disc: "DISC 2", its name, its length.
struct DiscHeading: View {
  let disc: DiscSection
  /// In the queue.
  var isSmall = false
  var ink = AnyShapeStyle(Ink.secondary)

  var body: some View {
    let font = isSmall ? Font.caption2 : .caption
    HStack(spacing: isSmall ? 6 : 8) {
      Text("Disc \(disc.number)").font(font.weight(.semibold)).textCase(.uppercase)
      if let title = disc.title { Text(title).font(font).lineLimit(1) }
      Spacer(minLength: 8)
      if let length = runtime(ms: disc.durationMs) { Text(length).font(font.monospacedDigit()) }
    }
    .foregroundStyle(ink)
    .accessibilityElement(children: .combine)
  }
}

/// The row under the pointer. A list gives a double click inside a selection the whole selection, so this says which song
/// was meant. Nothing is drawn from it.
@MainActor
final class RowPointer<ID: Hashable> {
  static var mostDragged: Int { 100 }

  private var row: ID?

  var isOnRow: Bool { row != nil }

  func moved(_ inside: Bool, over id: ID) {
    if inside { row = id } else if row == id { row = nil }
  }

  /// Whether `id`'s row brings the music when `selected` is dragged. AppKit reads the whole pasteboard again for each row
  /// of a drop, and stands still for a minute with 3,000 of them. So of many only one does, where the pointer is if that is
  /// known.
  func brings(_ id: ID, of selected: Set<ID>) -> Bool {
    guard selected.count > Self.mostDragged, selected.contains(id) else { return true }
    return (row.flatMap { selected.contains($0) ? $0 : nil } ?? selected.first) == id
  }

  /// Nil for Return.
  func doubleClicked(in ids: Set<ID>) -> ID? {
    guard NSApp.currentEvent?.type != .keyDown, let row, ids.contains(row) else { return nil }
    return row
  }
}

extension View {
  /// The plate under the pointer, not on a selected row. `isBoxed`: always there, and
  /// one step lighter under the pointer.
  func hoverPlate(isSelected: Bool, isBoxed: Bool = false) -> some View {
    modifier(HoverPlate(isSelected: isSelected, isBoxed: isBoxed))
  }

  func clearsOnEscape<ID: Hashable>(_ selection: Binding<Set<ID>>) -> some View {
    onKeyPress(.escape) {
      guard !selection.wrappedValue.isEmpty else { return .ignored }
      selection.wrappedValue = []
      return .handled
    }
  }
}

private struct HoverPlate: ViewModifier {
  let isSelected: Bool
  let isBoxed: Bool
  @State private var isHovered = false
  @Environment(\.colorSchemeContrast) private var contrast

  func body(content: Content) -> some View {
    content
      .background {
        if isHovered || isBoxed, !isSelected {
          let shape = RoundedRectangle(cornerRadius: 8, style: .continuous)
          shape
            .fill(.white.opacity(isHovered && isBoxed ? 0.1 : 0.06))
            .overlay { if isBoxed, contrast == .increased { shape.strokeBorder(.white.opacity(0.6)) } }
            .padding(.horizontal, -6)
        }
      }
      .onHover { isHovered = $0 }
  }
}
