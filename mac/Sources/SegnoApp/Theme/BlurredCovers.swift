import CoreImage
import SegnoClient

/// Covers as the backdrop needs them: small, soft and a little grey, each made once.
@MainActor
final class BlurredCovers {
  /// The copy's width. It is drawn about 1.2 times as wide as the window, so the design's radius of 72 pt in a window of
  /// 1440 pt is so many pixels here.
  private nonisolated static let width: CGFloat = 96
  private nonisolated static let radius = 72 * width / (1_440 * 1.2)
  private nonisolated static let saturation = 0.78
  private nonisolated static let context = CIContext(options: [.cacheIntermediates: false])

  private let covers: Covers
  /// Kept by hand, 35 KB each: a cache may forget one at any time, and the backdrop would lose its cover for a moment.
  private var images: [String: CGImage] = [:]
  private nonisolated static let most = 64

  init(covers: Covers) {
    self.covers = covers
  }

  func ready(_ cover: Cover) -> CGImage? {
    images[cover.id]
  }

  /// Nil when the cover cannot be read.
  func image(_ cover: Cover) async -> CGImage? {
    if let image = ready(cover) { return image }
    guard let source = try? await covers.image(cover, .small), let image = await Self.blur(source) else { return nil }
    if images.count >= Self.most { images.removeAll() }
    images[cover.id] = image
    return image
  }

  private var glows: [String: CGImage] = [:]

  /// The blurred cover, round and fading out, so that it has no edge.
  func glow(_ cover: Cover) async -> CGImage? {
    if let glow = glows[cover.id] { return glow }
    guard let blurred = await image(cover), let glow = await Self.round(blurred) else { return nil }
    if glows.count >= Self.most { glows.removeAll() }
    glows[cover.id] = glow
    return glow
  }

  @concurrent
  private nonisolated static func round(_ blurred: CGImage) async -> CGImage? {
    let image = CIImage(cgImage: blurred)
    let extent = image.extent
    let side = min(extent.width, extent.height)
    // Opaque to 0.27 of the shorter side from the centre, clear from 0.5.
    let mask = CIFilter(
      name: "CIRadialGradient",
      parameters: [
        "inputCenter": CIVector(x: extent.midX, y: extent.midY), "inputRadius0": 0.27 * side,
        "inputRadius1": 0.5 * side, "inputColor0": CIColor.white, "inputColor1": CIColor.clear,
      ])?.outputImage?.cropped(to: extent)
    guard let mask else { return nil }
    let faded = image.applyingFilter(
      "CIBlendWithAlphaMask",
      parameters: [kCIInputBackgroundImageKey: CIImage.empty(), kCIInputMaskImageKey: mask])
    return context.createCGImage(faded, from: extent)
  }

  @concurrent
  private nonisolated static func blur(_ image: CGImage) async -> CGImage? {
    let scale = width / CGFloat(image.width)
    let small = CIImage(cgImage: image).transformed(by: CGAffineTransform(scaleX: scale, y: scale))
    let soft = small.clampedToExtent()
      .applyingFilter("CIColorControls", parameters: [kCIInputSaturationKey: saturation])
      .applyingGaussianBlur(sigma: radius)
      .cropped(to: small.extent)
    return context.createCGImage(soft, from: small.extent)
  }
}
