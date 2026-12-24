import AppKit

/// The measures of Now Playing's list, and what a `List` in the sidebar style adds by itself.
enum UpNextMetrics {
  static let labelGap: CGFloat = 6
  static let titleGap: CGFloat = 5
  /// To the hairline.
  static let factsGap: CGFloat = 12
  /// From the hairline to the first row.
  static let headerGap: CGFloat = 8
  /// A list that scrolls starts so much lower, below the fade.
  static let scrollGap: CGFloat = 8
  /// The rows fade out under the hairline, and at the foot.
  static let topFade = listInset
  static let bottomFade: CGFloat = 24

  /// Between the numbers and the titles.
  static let numberGap: CGFloat = 10
  static let markHeight: CGFloat = 10
  /// One digit of the numbers, which are 12 high.
  static let digit = ("0" as NSString).size(withAttributes: [
    .font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
  ]).width

  static func numbers(digits: Int) -> CGFloat { (CGFloat(max(1, digits)) * digit).rounded(.up) }

  /// Over the capitals of the label, so that they stand level with the cover's top.
  static let labelInset: CGFloat = {
    let font = NSFont.systemFont(ofSize: 11, weight: .semibold)
    return (font.ascender - font.capHeight).rounded()
  }()

  // MARK: The system's list, measured

  /// Above the first row and under the last one.
  static let listInset: CGFloat = 10
  static let rowLeading: CGFloat = 16
  static let rowTrailing: CGFloat = 15
  /// What a row is higher than its content.
  static let rowExtra: CGFloat = 8
  static let leastRow: CGFloat = 24
}
