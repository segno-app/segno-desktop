import SegnoClient
import SwiftUI

// What the shelves and rows of Home, Artists and Search share.

/// A section heading with ‹ ›: its items page by whole ones and never scroll sideways, so no cover is ever cut. That is
/// why it is not a horizontal scroll view.
struct PagedSection<Content: View>: View {
  let title: String
  /// Of the cover under the pointer (design guide §4).
  var readout: String?
  let count: Int
  let pageSize: Int
  /// How far the content draws past its frame (shadows and glows).
  var bleed: CGFloat = 0
  @ViewBuilder let content: (Range<Int>) -> Content
  @State private var shownReadout: String?
  @State private var page = 0
  @State private var forward = true
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    let paging = Paging(page: page, size: pageSize, count: count)
    let (shown, pages, range) = (paging.shown, paging.pages, paging.range)
    VStack(alignment: .leading, spacing: 12) {
      HStack(spacing: 8) {
        CountedHeading(title: title)
        if let shownReadout {
          Text(shownReadout)
            .font(.system(size: 11))
            .foregroundStyle(Ink.tertiary)
            .lineLimit(1)
            .transition(.opacity)
        }
        Spacer(minLength: 8)
        if pages > 1 {
          PagerButtons(canGoBack: shown > 0, canGoForward: shown < pages - 1) {
            turn(to: shown - 1, forward: false)
          } forward: {
            turn(to: shown + 1, forward: true)
          }
        }
      }
      .frame(height: 24)
      .task(id: readout) {
        do { try await Task.sleep(for: AlbumCover.rest) } catch { return }
        // From one cover to the next only the words change.
        let fades = (shownReadout == nil) != (readout == nil) && !reduceMotion
        withAnimation(fades ? .easeOut(duration: 0.12) : nil) { shownReadout = readout }
      }
      content(range)
        .id(shown)
        .transition(
          reduceMotion
            ? .opacity
            : .asymmetric(
              insertion: .move(edge: forward ? .trailing : .leading).combined(with: .opacity),
              removal: .move(edge: forward ? .leading : .trailing).combined(with: .opacity))
        )
        // The turning page is clipped at the section's edges; hover plates and shadows stay whole.
        .padding(.horizontal, 8 + bleed)
        .padding(.vertical, bleed)
        .clipped()
        .padding(.horizontal, -8 - bleed)
        .padding(.vertical, -bleed)
    }
  }

  private func turn(to target: Int, forward: Bool) {
    self.forward = forward
    withAnimation(.easeOut(duration: 0.26)) { page = target }
  }
}

/// "ARTISTS 23".
struct CountedHeading: View {
  let title: String
  var total: Int?

  var body: some View {
    HStack(spacing: 8) {
      CapsHeading(title).foregroundStyle(Ink.secondary).fixedSize()
      if let total {
        Text(total.formatted()).font(.system(size: 11, weight: .semibold)).foregroundStyle(Ink.quaternary)
      }
    }
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(.isHeader)
  }
}

struct ShowAllButton: View {
  let action: () -> Void

  var body: some View {
    Button("Show All", action: action)
      .buttonStyle(.plain)
      .focusEffectDisabled()
      .font(.system(size: 12))
      .foregroundStyle(Ink.secondary)
  }
}

private struct PagerButtons: View {
  let canGoBack: Bool
  let canGoForward: Bool
  let back: () -> Void
  let forward: () -> Void

  var body: some View {
    HStack(spacing: 6) {
      button("chevron.left", "Previous", enabled: canGoBack, action: back)
      button("chevron.right", "Next", enabled: canGoForward, action: forward)
    }
  }

  private func button(_ symbol: String, _ help: String, enabled: Bool, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      Image(systemName: symbol)
        .font(.system(size: 13, weight: .semibold))
        .foregroundStyle(Color.white.opacity(enabled ? 0.65 : 0.2))
        .frame(width: 26, height: 26)
        .background(Circle().fill(.white.opacity(enabled ? 0.07 : 0)))
        .contentShape(Circle())
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .disabled(!enabled)
    .help(help)
  }
}

/// ▶ on a row's small cover: the cover dims and a click on it plays; the rest of the row keeps its own click (design
/// guide §4).
struct RowPlayOverlay: View {
  let size: CGFloat
  let help: String
  /// Of an album that it resumes.
  var ring: Double?
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      PlaySign(height: max(11, size * 0.28))
        .frame(width: size, height: size)
        .overlay { if let ring { PlayRing(part: ring, size: size < 48 ? .small : .large) } }
        .background(
          .black.opacity(0.45),
          in: RoundedRectangle(cornerRadius: PageMetrics.radius(cover: size, .small), style: .continuous)
        )
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .help(help)
  }
}

/// A row's title with the playing glyph before it (design guide §5), the title in the page's colour when it plays or is
/// exactly what was searched for.
struct PlayingTitle: View {
  @Environment(Theme.self) private var theme
  let title: String
  let playing: PlayingGlyph?
  var size: CGFloat = 15
  var weight = Font.Weight.regular
  /// The name of an artist who plays stays white (design guide §5).
  var isArtist = false

  var body: some View {
    HStack(spacing: 5) {
      if let playing {
        Image(systemName: playing.name)
          .font(.system(size: 11))
          .foregroundStyle(playing.isHere ? theme.text : Ink.secondary)
          .accessibilityLabel(playing.words)
      }
      Text(title)
        .font(.system(size: size, weight: weight))
        .foregroundStyle(playing != nil && !isArtist ? theme.text : Ink.primary)
        .lineLimit(1)
    }
  }
}

/// A playlist's picture: Segno's generated one as it is, an uploaded one like a cover, and without either the covers of
/// its first albums as one picture.
struct PlaylistPicture: View {
  let cover: Cover?
  let mosaic: [Cover]
  let size: CGFloat
  /// Of the picture. The four parts of a mosaic are always 472 wide.
  var width = Covers.Width.standard

  var body: some View {
    if let cover {
      CoverView(
        cover: cover, size: size, width: width, placeholder: "music.note.list", isFramed: !cover.generated)
    } else if mosaic.isEmpty {
      CoverView(cover: nil, size: size, width: width, placeholder: "music.note.list")
    } else {
      let tiles = HomeFacts.mosaic(mosaic)
      let shape = RoundedRectangle(cornerRadius: PageMetrics.radius(cover: size, width), style: .continuous)
      Grid(horizontalSpacing: 0, verticalSpacing: 0) {
        GridRow {
          tile(tiles[0])
          tile(tiles[1])
        }
        GridRow {
          tile(tiles[2])
          tile(tiles[3])
        }
      }
      .frame(width: size, height: size)
      .clipShape(shape)
      .overlay { Edge(shape: shape) }
      .accessibilityHidden(true)
    }
  }

  private func tile(_ cover: Cover) -> some View {
    CoverView(cover: cover, size: size / 2, width: .standard, isFramed: false)
  }
}

/// The same menu wherever a playlist is (REQ-BRW-07).
struct PlaylistMenu: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let id: String
  /// Nil until it is read.
  let playlist: Playlist?

  var body: some View {
    PlayItems(play: music.playlistPlay(of: id)) { music.press($0, playlist: id) }
    // Only the user's own.
    if let playlist, !playlist.readOnly {
      Divider()
      Button("Delete Playlist…", systemImage: "trash", role: .destructive) { navigation.askToDelete(playlist) }
    }
  }
}
