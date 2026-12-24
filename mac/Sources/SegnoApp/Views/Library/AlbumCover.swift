import SegnoClient
import SwiftUI

/// The cover of an album with its marks, from 64 pt on (design guide §4). A click opens the album, ▶ under the pointer
/// plays it. Home, Albums and the artist page all use this one.
struct AlbumCover: View {
  /// The pointer has to rest for so long, so that ▶ and the name do not flash up on every cover on its way.
  static let rest: Duration = .milliseconds(150)

  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  let album: Album
  let size: CGFloat
  /// On Home's Best New, where every album has four or five stars: no rating.
  var isBestNew = false
  var pointed: (Bool) -> Void = { _ in }
  @State private var isHovered = false
  @State private var showsPlay = false

  var body: some View {
    let marks = CoverMarks(cover: size)
    let isCurrent = album.id == music.currentAlbumID
    let heard = music.unfinished(album)
    ZStack {
      Button {
        navigation.open(.album(AlbumStub(album)))
      } label: {
        CoverView(cover: album.cover, size: size)
          .overlay(alignment: .topTrailing) {
            if !isBestNew { RatingMark(rating: music.rating(of: album), marks: marks).padding(marks.inset) }
          }
          .overlay(alignment: .bottomLeading) {
            // One at a time: ▶ before playing, playing before unfinished.
            if !showsPlay {
              if isCurrent {
                PlayingMark(glyph: music.playingGlyph, marks: marks).padding(marks.inset)
              } else if let heard {
                UnfinishedMark(part: heard, marks: marks).padding(marks.inset)
              }
            }
          }
      }
      .buttonStyle(.plain)
      .focusEffectDisabled()
      // A button says its own name and nothing of what is in it.
      .accessibilityLabel(music.words(for: album))
    }
    .overlay(alignment: .bottomLeading) {
      if showsPlay {
        CoverPlayButton(
          marks: marks, title: music.coverPlay(of: album).coverTitle, ring: music.playRing(of: album),
          action: { music.press(cover: album) }
        )
        .padding(marks.inset)
        .transition(.asymmetric(insertion: .opacity, removal: .identity))
      }
    }
    .onHover {
      isHovered = $0
      pointed($0)
    }
    .readsPageCover(album.cover)
    .task(id: isHovered) {
      guard isHovered else {
        showsPlay = false
        return
      }
      do { try await Task.sleep(for: Self.rest) } catch { return }
      withAnimation(reduceMotion ? nil : .easeOut(duration: 0.12)) { showsPlay = true }
    }
  }
}

extension View {
  /// Reads the large picture of the album's or playlist's page once the pointer rests here, so that the page opens with
  /// it (design guide §4).
  func readsPageCover(_ cover: Cover?) -> some View { modifier(ReadsPageCover(cover: cover)) }
}

private struct ReadsPageCover: ViewModifier {
  @Environment(Music.self) private var music
  let cover: Cover?
  @State private var isHovered = false

  func body(content: Content) -> some View {
    content
      .onHover { isHovered = $0 }
      .task(id: isHovered) {
        guard isHovered, let cover else { return }
        do { try await Task.sleep(for: .milliseconds(80)) } catch { return }
        _ = try? await music.covers.image(cover, .large)
      }
  }
}

/// The two sets of marks (design guide §4). The whole set changes at a cover of 120 pt.
struct CoverMarks: Equatable {
  /// From both edges, for every mark and ▶.
  let inset: CGFloat
  /// The rating's box and the playing mark's disc.
  let size: CGFloat
  let corner: CGFloat
  let digit: CGFloat
  let play: CGFloat
  /// ▶ itself.
  let playSign: CGFloat
  /// The ring of an unfinished album, across its outer edge, and its line.
  var ring: CGFloat { size == 16 ? 12 : 14 }
  var ringLine: CGFloat { 2.5 }
  /// The ring round ▶.
  var playRing: PlayRing.Size { size == 16 ? .small : .large }

  init(cover: CGFloat) {
    self =
      cover < 120
      ? CoverMarks(inset: 5, size: 16, corner: 4.5, digit: 10, play: 28, playSign: 11)
      : CoverMarks(inset: 7, size: 20, corner: 5.6, digit: 12, play: 36, playSign: 14)
  }

  private init(inset: CGFloat, size: CGFloat, corner: CGFloat, digit: CGFloat, play: CGFloat, playSign: CGFloat) {
    (self.inset, self.size, self.corner) = (inset, size, corner)
    (self.digit, self.play, self.playSign) = (digit, play, playSign)
  }

  /// The room of a playing sign in its disc.
  func room(for glyph: PlayingGlyph) -> CGSize {
    let isSmall = size == 16
    if glyph.isHere { return isSmall ? CGSize(width: 10, height: 7.5) : CGSize(width: 12, height: 9) }
    return switch glyph.name {
    case DeviceBadge.glyph(.phone): isSmall ? CGSize(width: 7, height: 9.5) : CGSize(width: 8, height: 12)
    case DeviceBadge.glyph(.laptop): isSmall ? CGSize(width: 11, height: 8) : CGSize(width: 13, height: 10)
    default: isSmall ? CGSize(width: 11, height: 9.5) : CGSize(width: 13, height: 12)
    }
  }
}

private struct RatingMark: View {
  @Environment(Theme.self) private var theme
  let rating: UInt8
  let marks: CoverMarks
  @AppStorage(ratingBadgesKey) private var isShown = true

  var body: some View {
    if isShown, rating > 0 {
      Text("\(rating)")
        .font(.system(size: marks.digit, weight: .semibold).monospacedDigit())
        .foregroundStyle(theme.marks.sign)
        .frame(width: marks.size, height: marks.size)
        .markGround(RoundedRectangle(cornerRadius: marks.corner, style: .continuous))
        .accessibilityLabel("Rated \(rating)")
    }
  }
}

private struct PlayingMark: View {
  @Environment(Theme.self) private var theme
  let glyph: PlayingGlyph
  let marks: CoverMarks

  var body: some View {
    // The speaker is as large without its waves as with them.
    let room = marks.room(for: glyph)
    Sign(name: glyph.name, scale: Sign.scale(of: glyph.isHere ? PlayingGlyph.playsHere : glyph.name, in: room))
      .foregroundStyle(theme.marks.sign)
      .frame(width: marks.size, height: marks.size)
      .markGround(Circle())
      .accessibilityElement()
      .accessibilityLabel(glyph.words)
  }
}

/// The part of an unfinished album that was heard, from the top and clockwise (design guide §4).
struct UnfinishedMark: View {
  @Environment(Theme.self) private var theme
  let part: Double
  let marks: CoverMarks

  var body: some View {
    HeardRing(part: part, across: marks.ring, line: marks.ringLine, track: theme.marks.track)
      .frame(width: marks.size, height: marks.size)
      .markGround(Circle())
      .accessibilityElement()
      .accessibilityLabel(AlbumFacts.unfinished(part))
  }
}

/// Round ▶ when it resumes: the ring of the unfinished mark, only larger (design guide §4).
struct PlayRing: View {
  enum Size {
    case small, large

    var across: CGFloat { self == .small ? 24 : 30 }
    var line: CGFloat { self == .small ? 2 : 2.5 }
  }

  @Environment(Theme.self) private var theme
  let part: Double
  let size: Size

  var body: some View {
    HeardRing(
      part: Self.drawn(part), across: size.across, line: size.line, track: theme.marks.playTrack,
      // In high contrast its line tells the rest, not only its colour.
      trackLine: theme.isHighContrast ? 1 : nil
    )
    .accessibilityHidden(true)
  }

  /// Never empty nor closed.
  nonisolated static func drawn(_ part: Double) -> Double { min(max(part, 0.05), 0.95) }
}

private struct HeardRing: View {
  @Environment(Theme.self) private var theme
  let part: Double
  /// To its outer edge.
  let across: CGFloat
  let line: CGFloat
  let track: Color
  var trackLine: CGFloat?

  var body: some View {
    ZStack {
      Circle().stroke(track, lineWidth: trackLine ?? line)
      Circle().trim(from: 0, to: part).stroke(theme.marks.sign, lineWidth: line).rotationEffect(.degrees(-90))
    }
    .frame(width: across - line, height: across - line)
  }
}

/// ▶ on a cover, by its height.
struct PlaySign: View {
  @Environment(Theme.self) private var theme
  let height: CGFloat

  var body: some View {
    Sign(name: "play.fill", scale: height / Sign.ink(of: "play.fill").height)
      .foregroundStyle(theme.marks.sign)
      // In the middle it looks too far left.
      .offset(x: 0.07 * height)
  }
}

/// On the system's glass (design guide §10).
private struct CoverPlayButton: View {
  let marks: CoverMarks
  let title: String
  let ring: Double?
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      PlaySign(height: marks.playSign)
        .frame(width: marks.play, height: marks.play)
        .overlay { if let ring { PlayRing(part: ring, size: marks.playRing) } }
        .contentShape(Circle())
    }
    .buttonStyle(.plain)
    .glassEffect(.regular.interactive(), in: .circle)
    .focusEffectDisabled()
    .help(title)
    .accessibilityLabel(title)
    // VoiceOver would read the tooltip too.
    .accessibilityHint("")
  }
}

/// A symbol measured by what is drawn of it, not by its font or its box, which has other margins for every symbol.
struct Sign: View {
  /// Large enough to measure well.
  private static let pointSize: CGFloat = 100
  @MainActor private static var known: [String: NSImage] = [:]

  let name: String
  /// Of its size at 100 pt.
  let scale: CGFloat

  var body: some View {
    let ink = Self.ink(of: name)
    Image(nsImage: Self.image(name))
      .resizable()
      .frame(width: ink.width * scale, height: ink.height * scale)
  }

  /// So large that it just fits into `room`.
  static func scale(of name: String, in room: CGSize) -> CGFloat {
    let ink = ink(of: name)
    return min(room.width / ink.width, room.height / ink.height)
  }

  static func ink(of name: String) -> CGSize { image(name).size }

  /// The symbol without its margins.
  private static func image(_ name: String) -> NSImage {
    if let image = known[name] { return image }
    let look = NSImage.SymbolConfiguration(pointSize: pointSize, weight: .semibold)
    guard let symbol = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(look),
      let ink = drawn(symbol)
    else { return NSImage(size: CGSize(width: 1, height: 1)) }
    let image = NSImage(size: ink.size, flipped: false) { _ in
      symbol.draw(at: CGPoint(x: -ink.minX, y: -ink.minY), from: .zero, operation: .sourceOver, fraction: 1)
      return true
    }
    image.isTemplate = true
    known[name] = image
    return image
  }

  private static func drawn(_ symbol: NSImage) -> CGRect? {
    let (width, height) = (Int(symbol.size.width.rounded(.up)), Int(symbol.size.height.rounded(.up)))
    guard
      let context = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 4 * width,
        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return nil }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    symbol.draw(at: .zero, from: .zero, operation: .sourceOver, fraction: 1)
    NSGraphicsContext.restoreGraphicsState()
    guard let pixels = context.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
    let inked = (0..<width * height).filter { pixels[4 * $0 + 3] > 127 }
    let (columns, rows) = (inked.map { $0 % width }, inked.map { $0 / width })
    guard let left = columns.min(), let right = columns.max(), let top = rows.min(), let bottom = rows.max() else {
      return nil
    }
    // The first row of the pixels is the top one.
    return CGRect(x: left, y: height - 1 - bottom, width: right - left + 1, height: bottom - top + 1)
  }
}
