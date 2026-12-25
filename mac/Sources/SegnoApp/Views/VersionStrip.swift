import SegnoClient
import SwiftUI

/// Says that the app and Segno do not fit together, at the top of the page (REQ-SES-09, design guide §7). It cannot be
/// closed.
///
/// macOS has no component for a lasting message in a window, so it is a plain bar, under which the page scrolls as under
/// the toolbar.
struct VersionStrip: View {
  @Environment(Music.self) private var music

  var body: some View {
    if let words = Words.of(music.versions) {
      HStack(alignment: .firstTextBaseline, spacing: 6) {
        Image(systemName: "exclamationmark.triangle").foregroundStyle(Color.warning).accessibilityHidden(true)
        Text(words)
      }
      .font(.callout)
      .padding(.horizontal, PageMetrics.margin(width: 0))
      .padding(.vertical, 6)
      .frame(maxWidth: .infinity)
      .accessibilityElement(children: .combine)
    }
  }
}

/// A screen reader says it once, when it begins, wherever it is shown.
struct SaysVersions: ViewModifier {
  let versions: Versions

  func body(content: Content) -> some View {
    content.onChange(of: versions, initial: true) {
      if let words = Words.of(versions) { AccessibilityNotification.Announcement(words).post() }
    }
  }
}
