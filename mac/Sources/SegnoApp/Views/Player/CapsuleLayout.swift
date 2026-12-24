import SwiftUI

/// Every size of the capsule: one line, 46 pt high. The narrowest window has room for the
/// widest one, so it never shrinks.
struct CapsuleLayout: Equatable {
  static let height: CGFloat = 46
  /// What stands above the capsule has its foot here, from the window's bottom.
  static let noticeBottom = PageMetrics.bottom + height + 10
  static let trackToTrailing: CGFloat = 12
  static let cover: CGFloat = 32
  static let coverGap: CGFloat = 10
  /// The song's line, from the capsule's top. Under it the seek bar catches clicks down to the capsule's foot.
  static let lineTop: CGFloat = 10
  static let lineHeight: CGFloat = 16
  static let seekTop: CGFloat = 27
  static let seekHeight = height - seekTop
  /// Of the drawn bar, in the strip that catches clicks.
  static let seekCentre = 33.5 - seekTop
  static let timeGap: CGFloat = 10
  static let pillHeight: CGFloat = 30
  static let pillMaxWidth: CGFloat = 128

  static let width: CGFloat = 572
  static let leading: CGFloat = 12
  static let transportToTrack: CGFloat = 14

  let hasPill: Bool

  /// Beside the pill its radius of 15 and these 8 are the capsule's 23, so both ends have one centre.
  var trailing: CGFloat { hasPill ? 8 : 14 }
}

/// A glyph of the capsule: its size, the frame that catches clicks, and how strong its white is.
struct CapsuleGlyph: Equatable {
  static let side = CapsuleGlyph(size: 15, frame: 28, ink: 0.82, hoverInk: 0.98)
  static let play = CapsuleGlyph(size: 22, frame: 36, ink: 0.96, hoverInk: 1)
  static let wing = wing(size: 12, frame: 26)
  /// Shuffle and Repeat, or a DJ's Dislike and Skip Album, are quieter than the other three.
  static func wing(size: CGFloat, frame: CGFloat) -> CapsuleGlyph {
    CapsuleGlyph(
      size: size, frame: frame, weight: .regular, ink: 0.36, hoverInk: 0.86, contrastInk: 0.56, contrastHoverInk: 0.94)
  }
  static let speaker = CapsuleGlyph(size: 14, frame: 28, weight: .medium, ink: 0.74, hoverInk: 0.96)
  /// A calm state, no alarm.
  static let muted = CapsuleGlyph(size: 14, frame: 28, weight: .medium, ink: 0.42, hoverInk: 0.96)

  let size: CGFloat
  let frame: CGFloat
  var weight = Font.Weight.semibold
  let ink: Double
  let hoverInk: Double
  /// With Increase Contrast, where it is another one.
  var contrastInk: Double?
  var contrastHoverInk: Double?

  func ink(isHovered: Bool, isHighContrast: Bool) -> Double {
    isHovered
      ? (isHighContrast ? contrastHoverInk : nil) ?? hoverInk : (isHighContrast ? contrastInk : nil) ?? ink
  }
}

/// A button of the capsule. It is not in the key loop: the menus have the keys.
struct CapsuleButton: View {
  @Environment(\.colorSchemeContrast) private var contrast
  @Environment(\.isEnabled) private var isEnabled
  let title: String
  let symbol: String
  let glyph: CapsuleGlyph
  var help: String?
  /// play.fill looks left of its centre.
  var nudge: CGFloat = 0
  /// Full white, for a moment or while it is on.
  var isLit = false
  /// While it is lit (design guide §11).
  var hasPlate = false
  let action: () -> Void
  @State private var isHovered = false

  var body: some View {
    let ink = glyph.ink(isHovered: isHovered && isEnabled, isHighContrast: contrast == .increased)
    Button(action: action) {
      Image(systemName: symbol)
        .font(.system(size: glyph.size, weight: glyph.weight))
        .foregroundStyle(.white.opacity(isLit ? 1 : ink))
        .offset(x: nudge)
        .frame(width: glyph.frame, height: glyph.frame)
        .background { if isLit, hasPlate { plate } }
        .contentShape(.circle)
        .onHover { isHovered = $0 }
    }
    .modifier(QuietButton())
    .opacity(isEnabled ? 1 : 0.35)
    .help(help ?? title)
    .accessibilityLabel(title)
    // VoiceOver reads the tooltip too, and has the title already.
    .accessibilityHint(help.flatMap { $0 == title ? nil : $0 } ?? "")
  }

  private var plate: some View {
    let isHighContrast = contrast == .increased
    return Circle()
      .fill(.white.opacity(isHighContrast ? 0.3 : isHovered && isEnabled ? 0.22 : 0.16))
      .strokeBorder(.white.opacity(isHighContrast ? 0.6 : 0))
  }
}

/// Plain, without a focus ring.
struct QuietButton: ViewModifier {
  func body(content: Content) -> some View {
    content.buttonStyle(.plain).focusable(false).focusEffectDisabled()
  }
}
