import SegnoClient
import SwiftUI

/// A cover at its place. It draws a picture that is decoded already in its first frame, and keeps the
/// one it has until the next is ready (REQ-BRW-11).
struct CoverView: View {
  /// Segno did not answer: it may the next time.
  private static let retry: Duration = .seconds(15)

  @Environment(Music.self) private var music
  let cover: Cover?
  let size: CGFloat
  var width = Covers.Width.standard
  /// An artist's picture.
  var isCircle = false
  var placeholder = "music.note"
  /// Not a picture that brings its own shape and shadow, or a part of a larger one.
  var isFramed = true
  /// The next picture fades in over this one, and only in its full width.
  var fades = false
  @State private var shown: CGImage?
  @State private var isMissing = false

  private struct Wanted: Equatable {
    let id: String?
    let width: Covers.Width
  }

  var body: some View {
    let radius = isCircle ? size / 2 : isFramed ? PageMetrics.radius(cover: size, width) : 0
    let shape = RoundedRectangle(cornerRadius: radius, style: isCircle ? .circular : .continuous)
    ZStack {
      if let cover,
        let image = fades ? shown ?? music.covers.ready(cover, width) : music.covers.ready(cover, width) ?? shown
      {
        Image(decorative: image, scale: 1).resizable().scaledToFill()
          .id(fades ? ObjectIdentifier(image) : nil)
          .transition(.opacity)
      } else {
        Ink.quaternary.opacity(isFramed ? 0.5 : 0)
        if cover == nil || isMissing {
          Image(systemName: placeholder).font(.system(size: size * 0.4)).foregroundStyle(Ink.tertiary)
        }
      }
    }
    .animation(fades ? .easeInOut(duration: 0.45) : nil, value: shown.map(ObjectIdentifier.init))
    .frame(width: size, height: size)
    .clipShape(shape)
    .overlay { if isFramed { Edge(shape: shape) } }
    .task(id: Wanted(id: cover?.id, width: width)) { await load() }
    .accessibilityHidden(true)
  }

  private func load() async {
    isMissing = false
    guard let cover else {
      shown = nil
      return
    }
    while !Task.isCancelled {
      do {
        let image = try await music.covers.image(cover, width)
        if !Task.isCancelled { shown = image }
        return
      } catch ReadError.NoAnswer {
        try? await Task.sleep(for: Self.retry)
      } catch {
        if !Task.isCancelled { (shown, isMissing) = (nil, true) }
        return
      }
    }
  }
}
