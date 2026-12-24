import QuartzCore
import SegnoClient
import SwiftUI

/// Behind the whole window, the toolbar included: the base, the blurred cover, a big and a small glow
/// in the palette's backdrop colour, a vignette and a diagonal shade.
struct Backdrop: View {
  @Environment(Theme.self) private var theme
  @Environment(NowPlaying.self) private var nowPlaying

  var body: some View {
    BackdropLayers(
      palette: theme.palette, cover: theme.cover, coverStrength: nowPlaying.isShown ? 0.30 : 0.15,
      isPlain: theme.isHighContrast,
      fadeSeconds: theme.isStill ? 0 : Theme.fadeSeconds
    )
    .ignoresSafeArea()
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }
}

/// Layers and not SwiftUI views: while the window is resized only their frames change.
private struct BackdropLayers: NSViewRepresentable {
  let palette: Palette
  let cover: CGImage?
  let coverStrength: Float
  let isPlain: Bool
  let fadeSeconds: Double

  func makeNSView(context: Context) -> BackdropView { BackdropView() }

  func updateNSView(_ view: BackdropView, context: Context) {
    view.show(palette, isPlain ? nil : cover, coverStrength, isPlain: isPlain, fadeSeconds: fadeSeconds)
  }
}

@MainActor
private final class BackdropView: NSView {
  private struct Shown: Equatable {
    let palette: Palette
    let cover: CGImage?
    let coverStrength: Float
    let isPlain: Bool
  }

  private static let coverScale: CGFloat = 1.2

  private let content = CALayer()
  private let cover = CALayer()
  private let bigGlow = CAGradientLayer()
  private let smallGlow = CAGradientLayer()
  private let vignette = CAGradientLayer()
  private let diagonal = CAGradientLayer()
  private var shown: Shown?

  init() {
    super.init(frame: .zero)
    wantsLayer = true
    layer?.backgroundColor = NSColor(.windowBase).cgColor
    content.masksToBounds = true
    cover.contentsGravity = .resizeAspectFill
    for gradient in [bigGlow, smallGlow, vignette] { gradient.type = .radial }
    vignette.colors = [NSColor.clear.cgColor, NSColor(rgb: 0, alpha: 0.48).cgColor]
    // From the top left to the bottom right. A layer's origin is at the bottom left.
    diagonal.startPoint = CGPoint(x: 0, y: 1)
    diagonal.endPoint = CGPoint(x: 1, y: 0)
    diagonal.colors = [
      NSColor(rgb: 0, alpha: 0.18).cgColor, NSColor(rgb: 0x06080A, alpha: 0.48).cgColor,
      NSColor(rgb: 0, alpha: 0.72).cgColor,
    ]
    for part in [cover, bigGlow, smallGlow, vignette, diagonal] { content.addSublayer(part) }
    layer?.addSublayer(content)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { nil }

  override var isOpaque: Bool { true }

  func show(_ palette: Palette, _ image: CGImage?, _ strength: Float, isPlain: Bool, fadeSeconds: Double) {
    let next = Shown(palette: palette, cover: image, coverStrength: strength, isPlain: isPlain)
    guard next != shown else { return }
    let isFirst = shown == nil
    shown = next
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    if !isFirst, fadeSeconds > 0 {
      let fade = CATransition()
      fade.type = .fade
      fade.duration = fadeSeconds
      fade.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
      content.add(fade, forKey: "colour")
    }
    cover.contents = image
    cover.opacity = strength
    let glows = isPlain ? 0 : palette.strength
    func glow(_ opacity: Double) -> CGColor { NSColor(rgb: palette.backdrop, alpha: opacity * glows).cgColor }
    bigGlow.colors = [glow(0.34), glow(0)]
    smallGlow.colors = [glow(0.26), glow(0.08), glow(0)]
    CATransaction.commit()
  }

  override func layout() {
    super.layout()
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    content.frame = bounds
    cover.frame = bounds.insetBy(
      dx: -bounds.width * (Self.coverScale - 1) / 2, dy: -bounds.height * (Self.coverScale - 1) / 2)
    for gradient in [bigGlow, smallGlow, vignette, diagonal] { gradient.frame = bounds }
    let (longer, shorter) = (max(bounds.width, bounds.height), min(bounds.width, bounds.height))
    place(bigGlow, at: CGPoint(x: 0.34, y: 0.46), from: 24, to: 0.72 * longer, stops: 2)
    place(smallGlow, at: CGPoint(x: 0.34, y: 0.36), from: 8, to: 0.48 * longer, stops: 3)
    place(vignette, at: CGPoint(x: 0.50, y: 0.43), from: 0.24 * shorter, to: 0.78 * longer, stops: 2)
    CATransaction.commit()
  }

  /// A round gradient about `center`, which is in parts of the window from its top left. The radii are in points.
  private func place(_ gradient: CAGradientLayer, at center: CGPoint, from: CGFloat, to: CGFloat, stops: Int) {
    guard bounds.width > 0, bounds.height > 0 else { return }
    let middle = CGPoint(x: center.x, y: 1 - center.y)
    gradient.startPoint = middle
    gradient.endPoint = CGPoint(x: middle.x + to / bounds.width, y: middle.y + to / bounds.height)
    let start = min(from / to, 1)
    gradient.locations = (0..<stops).map { stop in
      NSNumber(value: Double(start + (1 - start) * CGFloat(stop) / CGFloat(stops - 1)))
    }
  }
}
