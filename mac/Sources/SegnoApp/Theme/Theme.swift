import Observation
import SegnoClient
import SwiftUI

/// The one colour of the window (REQ-COL-01, 04, 05). The core decides whose it is; only this class receives it, and
/// everything painted with it changes in one fade.
@MainActor @Observable
final class Theme {
  /// The backdrop and the controls fade together.
  static let fadeSeconds = 0.35

  /// Until the core has said the first one: what Segno itself falls back to (§6.7).
  static let first = Palette(
    raw: 0x47949C, text: 0x68BEC7, onAccent: 0x0B0D0F, backdrop: 0x3A7B82, strength: 1)

  private(set) var palette = first
  /// The cover behind the backdrop, blurred. Without one it is the palette alone.
  private(set) var cover: CGImage?

  /// Set by the window from what the user chose in System Settings (REQ-COL-08).
  var isStill = false
  var isHighContrast = false

  @ObservationIgnored private let blurred: BlurredCovers
  @ObservationIgnored private var loading: Task<Void, Never>?

  init(covers: Covers) {
    blurred = BlurredCovers(covers: covers)
  }

  /// For fills and symbols.
  var fill: Color { isHighContrast ? .primary : Color(rgb: palette.raw) }
  /// For text.
  var text: Color { isHighContrast ? .primary : Color(rgb: palette.text) }

  /// The capsule's glass: the album's hue, nearly black, so that its white reads over every page.
  /// Without an album it is grey.
  var capsuleTint: Color {
    guard palette != Self.first, !isHighContrast else { return Color(rgb: 0x161619).opacity(0.40) }
    let colour = NSColor(rgb: palette.raw)
    return Color(
      hue: colour.hueComponent, saturation: min(colour.saturationComponent, 0.14), brightness: 0.12, opacity: 0.40)
  }

  var marks: MarkColours { isHighContrast ? .highContrast : .normal }

  /// The colour does not wait for its cover, which fades in when it is there (REQ-COL-05).
  func take(_ colour: Colour) {
    loading?.cancel()
    let cover = colour.cover.flatMap(blurred.ready)
    show(colour.palette, cover)
    guard cover == nil, let wanted = colour.cover else { return }
    loading = Task { [blurred] in
      guard let image = await blurred.image(wanted), !Task.isCancelled else { return }
      show(colour.palette, image)
    }
  }

  private func show(_ palette: Palette, _ cover: CGImage?) {
    guard palette != self.palette || cover !== self.cover else { return }
    withAnimation(isStill ? nil : .easeInOut(duration: Self.fadeSeconds)) {
      self.palette = palette
      self.cover = cover
    }
  }

  /// The colours of a cover as they glow under it (Home's large cover). Nil when the cover cannot be read.
  func glow(of cover: Cover) async -> CGImage? {
    await blurred.glow(cover)
  }

  /// An album's own colour as it glows under its cover in Best New.
  func shade(of palette: Palette?) -> Color {
    isHighContrast ? .clear : Color(rgb: (palette ?? Self.first).raw).opacity(0.22)
  }

  /// Blurs a cover ahead of the page that will show it.
  func prepare(_ cover: Cover) async {
    _ = await blurred.image(cover)
  }
}
