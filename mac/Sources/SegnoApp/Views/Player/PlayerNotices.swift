import SwiftUI

/// The one place above the capsule (REQ-CON-07, 11; REQ-QUE-07): what did not work, the lost connection as long as it
/// lasts, or a dislike that can be undone. Nothing moves for them.
struct PlayerNotices: View {
  @Environment(Music.self) private var music

  var body: some View {
    let dislike = music.player.disliked
    ZStack(alignment: .bottom) {
      if let said = music.said {
        readout(said.words, "exclamationmark.triangle.fill", Color.warning)
      } else if music.connection == .reconnecting {
        readout("Reconnecting…", "wifi.exclamationmark", .secondary)
          .help("The connection to Segno was lost. The app keeps trying.")
      } else if let dislike {
        DislikeNotice(dislike: dislike)
          .transition(.opacity.combined(with: .move(edge: .bottom)))
      }
    }
    .animation(.easeOut(duration: 0.2), value: dislike)
    .padding(.bottom, CapsuleLayout.noticeBottom)
    .task(id: music.said) {
      guard let said = music.said else { return }
      AccessibilityNotification.Announcement(said.words).post()
    }
    .task(id: dislike) {
      guard let dislike else { return }
      AccessibilityNotification.Announcement(dislike.words).post()
    }
    .modifier(UndoesDislike())
  }

  private func readout(_ words: String, _ symbol: String, _ colour: some ShapeStyle) -> some View {
    HStack(spacing: 5) {
      Image(systemName: symbol).foregroundStyle(colour).accessibilityHidden(true)
      Text(words)
    }
    .font(.caption)
    .foregroundStyle(.secondary)
    .padding(.horizontal, 10)
    .padding(.vertical, 4)
    .glassEffect(.regular, in: .capsule)
    .fixedSize()
  }
}

extension Dislike {
  var words: String { "\(albumName) won't play on \(stationName)" }
}

/// "Hydra won't play on Liked", with Undo.
private struct DislikeNotice: View {
  @Environment(Music.self) private var music
  @Environment(\.undoManager) private var undoManager
  let dislike: Dislike

  var body: some View {
    HStack(spacing: 8) {
      Image(systemName: "hand.thumbsdown.fill").foregroundStyle(.secondary).accessibilityHidden(true)
      Text(dislike.words)
        .lineLimit(1)
        .truncationMode(.middle)
        .frame(maxWidth: 360, alignment: .leading)
      Button {
        // Not twice with a double click.
        guard music.player.disliked == dislike else { return }
        undoManager?.removeAllActions(withTarget: dislike)
        music.undo(dislike)
      } label: {
        HStack(spacing: 4) {
          Text("Undo").fontWeight(.semibold)
          Text("⌘Z").foregroundStyle(.secondary)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(.quaternary, in: .capsule)
      }
      .modifier(QuietButton())
      .accessibilityLabel("Undo")
    }
    .font(.callout)
    .padding(.leading, 12)
    .padding(.trailing, 6)
    .frame(height: 32)
    .glassEffect(.regular, in: .capsule)
    .fixedSize()
  }
}

/// Edit > Undo Dislike, which outlasts the message.
private struct UndoesDislike: ViewModifier {
  @Environment(Music.self) private var music
  @Environment(\.undoManager) private var undoManager

  func body(content: Content) -> some View {
    content
      .onChange(of: music.player.disliked) { _, dislike in
        guard let dislike, let undoManager else { return }
        // The undo manager does not keep its target, so what it does then has to.
        undoManager.registerUndo(withTarget: dislike) { [weak music, held = dislike] _ in
          MainActor.assumeIsolated { music?.undo(held) }
        }
        undoManager.setActionName("Dislike")
      }
  }
}
