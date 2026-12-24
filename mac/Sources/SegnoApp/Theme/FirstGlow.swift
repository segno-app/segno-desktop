import SwiftUI

/// Behind the pages before the library: the first backdrop's colour as a soft glow from above (design guide §10).
struct FirstGlow: View {
  static let color = Color(rgb: Theme.first.backdrop)

  @Environment(\.colorSchemeContrast) private var contrast

  var body: some View {
    if contrast == .standard {
      GeometryReader { window in
        RadialGradient(
          colors: [Self.color.opacity(0.45), Self.color.opacity(0)], center: UnitPoint(x: 0.5, y: 0.12), startRadius: 0,
          endRadius: max(window.size.width, window.size.height) * 0.7)
      }
      .ignoresSafeArea()
      .accessibilityHidden(true)
    }
  }
}
