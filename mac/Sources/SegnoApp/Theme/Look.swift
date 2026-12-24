import SwiftUI

// What several views share. All fixed colours of the app are in this folder, and the album's comes from `Theme` (REQ-COL-04).

/// White on the window, in four strengths (design guide §3). The last one never carries information alone.
enum Ink {
  static let primary = Color.white.opacity(0.92)
  static let secondary = Color.white.opacity(0.60)
  static let tertiary = Color.white.opacity(0.42)
  static let quaternary = Color.white.opacity(0.28)

  /// A row's text. On a selected row it is the selection's own.
  static func row(_ style: some ShapeStyle, isSelected: Bool) -> AnyShapeStyle {
    isSelected ? AnyShapeStyle(Color(nsColor: .alternateSelectedControlTextColor)) : AnyShapeStyle(style)
  }
}

extension Color {
  /// The window under the backdrop.
  static let windowBase = Color(rgb: 0x090B0D)
  /// Under what stands over a page like a menu.
  static let menu = Color(nsColor: .windowBackgroundColor)

  /// A sign that something did not work, as everywhere on macOS.
  static let warning = Color.orange
  /// Of a form that was refused.
  static let failure = Color.red

  /// As Segno writes its colours: sRGB, `0xRRGGBB`.
  init(rgb: UInt32) {
    self.init(nsColor: NSColor(rgb: rgb))
  }
}

extension NSColor {
  convenience init(rgb: UInt32, alpha: Double = 1) {
    func part(_ shift: UInt32) -> Double { Double((rgb >> shift) & 0xFF) / 255 }
    self.init(srgbRed: part(16), green: part(8), blue: part(0), alpha: alpha)
  }
}

extension View {
  /// The toolbar's symbols: smaller and lighter than the toolbar draws them by itself.
  func toolbarSymbol() -> some View {
    imageScale(.medium).fontWeight(.light).opacity(0.85)
  }
}

enum PageMetrics {
  /// From the toolbar to the first element of every page.
  static let top: CGFloat = 16
  /// Between the last row of a page and the player.
  static let bottom: CGFloat = 16

  /// 40, or 24 in a narrow page.
  static func margin(width: CGFloat) -> CGFloat { width < 640 ? 24 : 40 }

  /// The corners of a cover (design guide §4, 10). The large one of a page has the system's.
  static func radius(cover size: CGFloat, _ width: Covers.Width) -> CGFloat {
    switch width {
    case .large, .full: 10
    case .small, .standard: size < 48 ? 4 : size < 120 ? 6 : 8
    }
  }
}

/// The marks on covers (design guide §4). They have no album colour: they stand on every cover.
struct MarkColours {
  let ground: Color
  let sign: Color
  let edge: Color
  /// The part of the ring that was not heard.
  let track: Color
  /// The same round ▶, whose ground is lighter.
  let playTrack: Color

  static let normal = MarkColours(
    ground: .black.opacity(0.78), sign: .white.opacity(0.94), edge: .white.opacity(0.14), track: .white.opacity(0.20),
    playTrack: .white.opacity(0.30))
  static let highContrast = MarkColours(
    ground: Color(nsColor: .windowBackgroundColor), sign: .primary, edge: .primary, track: .primary.opacity(0.3),
    playTrack: .primary)
}

extension View {
  func markGround(_ shape: some InsettableShape) -> some View {
    modifier(MarkGround(shape: shape))
  }
}

private struct MarkGround<Outline: InsettableShape>: ViewModifier {
  @Environment(Theme.self) private var theme
  let shape: Outline

  func body(content: Content) -> some View {
    content.background { shape.fill(theme.marks.ground) }.overlay { Edge(shape: shape) }
  }
}

/// The fine line inside a cover and its marks: one pixel. It lets a black cover show on the black window.
struct Edge<Outline: InsettableShape>: View {
  @Environment(Theme.self) private var theme
  @Environment(\.displayScale) private var displayScale
  let shape: Outline

  var body: some View {
    shape.strokeBorder(theme.marks.edge, lineWidth: 1 / displayScale)
  }
}

/// Small capitals, for the headings of shelves and sections.
struct CapsHeading: View {
  let text: String

  init(_ text: String) {
    self.text = text
  }

  var body: some View {
    Text(text.uppercased()).font(.system(size: 11, weight: .semibold)).tracking(1.1)
  }
}

/// How a page arrives. The old one goes at once.
struct Arrival: Equatable {
  let travel: CGFloat
  let seconds: TimeInterval

  static let page = Arrival(travel: 24, seconds: 0.22)
  /// The page starts over in its place.
  static let fade = Arrival(travel: 0, seconds: 0.18)
}
