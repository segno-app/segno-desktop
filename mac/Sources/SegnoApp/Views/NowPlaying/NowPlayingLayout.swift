import SwiftUI

/// Where everything of Now Playing is. Only the window's size decides that, so nothing moves from
/// song to song.
struct NowPlayingLayout: Equatable {
  static let margin: CGFloat = 40
  /// Between the player and the list.
  static let gap: CGFloat = 64
  static let mostCover: CGFloat = 600
  /// The list goes before the width makes the cover, and with it the title, narrower than this.
  static let leastCoverBesideList: CGFloat = 360
  static let list: ClosedRange<CGFloat> = 320...440
  static let titleTop: CGFloat = 16
  static let title: CGFloat = 31
  static let lineGap: CGFloat = 4
  static let credit: CGFloat = 21
  static let underCover = titleTop + title + lineGap + credit + NowPlayingControlsLayout.height

  let hasList: Bool
  let cover: CGFloat
  let list: CGFloat

  init(_ size: CGSize) {
    let height = size.height - 2 * Self.margin - Self.underCover
    let width = size.width - 2 * Self.margin
    let beside = width - Self.gap - Self.list.lowerBound
    let cover = min(height, beside, Self.mostCover).rounded(.down)
    hasList = beside >= Self.leastCoverBesideList && cover >= 220
    self.cover = hasList ? cover : min(max(min(width, height), 180), 480).rounded(.down)
    list = hasList ? min(width - Self.gap - cover, Self.list.upperBound).rounded(.down) : 0
  }
}

/// Under the title and the artist: the seek bar with its times, and the transport.
enum NowPlayingControlsLayout {
  /// From the top of the block.
  static let line: CGFloat = 19
  static let times = line + SeekLook.nowPlaying.line + 5
  static let transport = times + 14 + 14
  static let transportHeight: CGFloat = 56
  static let height = transport + transportHeight
  /// The strip that catches clicks has the line in its middle.
  static let seek = line + SeekLook.nowPlaying.line / 2 - SeekLook.nowPlaying.centre

  /// Previous and Next stand this far from the middle of Play, and Shuffle and Repeat, or a DJ's two buttons, twice as far, so that they end with
  /// the cover.
  static func step(cover: CGFloat) -> CGFloat { max(0, min(88, ((cover - 36) / 4).rounded(.down))) }

  static func look(cover: CGFloat) -> TransportLook {
    let step = step(cover: cover)
    let side = CapsuleGlyph(size: 24, frame: 44, ink: 0.82, hoverInk: 0.98)
    let play = CapsuleGlyph(size: 36, frame: 56, ink: 0.96, hoverInk: 1)
    let wing = CapsuleGlyph.wing(size: 16, frame: 34)
    return TransportLook(
      side: side, play: play, wing: wing, gap: step - (play.frame + side.frame) / 2,
      wingGap: step - (side.frame + wing.frame) / 2, nudge: 2)
  }
}

/// Now Playing's toolbar gives way in steps, so that nothing goes into » in a narrow window.
struct NowPlayingToolbarLayout: Equatable {
  enum Sections { case words, symbols, none }

  let sections: Sections
  /// Of the DJ and of another device.
  let showsNames: Bool
  let slider: CGFloat

  init(width: CGFloat) {
    (sections, showsNames, slider) =
      switch width {
      case 1_000...: (.words, true, 120)
      case 900...: (.symbols, true, 96)
      case 700...: (.symbols, false, 88)
      default: (.none, false, 80)
      }
  }
}
