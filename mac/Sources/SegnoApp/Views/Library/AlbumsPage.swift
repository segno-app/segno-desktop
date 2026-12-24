import SegnoClient
import SwiftUI

/// All albums in one of five orders (REQ-BRW-03).
struct AlbumsPage: View {
  static let orderKey = "albums-sort"

  @Environment(Music.self) private var music
  @AppStorage(Self.orderKey) private var orderName = AlbumOrder.added.name
  @State private var width = PageWidth.last

  private var order: AlbumOrder { AlbumOrder(name: orderName) }

  var body: some View {
    let order = order
    let read = music.pages[albums: order]
    let count = read.value.flatMap { groups in read.count(shown: groups.reduce(0) { $0 + $1.albums.count }) }
    let layout = AlbumsLayout(width: width, count: count ?? 0)
    ScrollViewReader { proxy in
      ScrollView {
        VStack(alignment: .leading, spacing: 8) {
          controls(layout, count: count).id("top")
          if let groups = read.value {
            if groups.isEmpty {
              ContentUnavailableView(
                "No Albums", systemImage: "square.stack", description: Text("Nothing in this sort yet."))
            }
            grid(groups, layout)
          } else if let failure = read.failure {
            FailureView(title: "Couldn’t Load Albums", message: failure)
          } else {
            LoadingView()
          }
        }
        .pageContent(margin: layout.margin)
      }
      .measuresPageWidth($width)
      .onChange(of: order) { proxy.scrollTo("top", anchor: .top) }
    }
    .navigationTitle("Albums")
    .shows(.playing)
    .reads(
      \.[albums: order], start: { try await AlbumGroup.start($0, order) },
      { try await AlbumGroup.read($0, order) })
  }

  private func grid(_ groups: [AlbumGroup], _ layout: AlbumsLayout) -> some View {
    let column = GridItem(.fixed(layout.tile), spacing: layout.gap, alignment: .top)
    return LazyVGrid(columns: Array(repeating: column, count: layout.columns), alignment: .leading, spacing: 22) {
      ForEach(groups) { group in
        SwiftUI.Section {
          ForEach(group.albums, id: \.id) { album in
            AlbumTile(album: album, size: layout.tile, detail: AlbumFacts.tileLine(album))
          }
        } header: {
          BrowserHeading(title: group.title, isLetter: group.isLetter)
        }
      }
    }
  }

  /// The orders and the count. Where the five do not fit beside it they fold into a menu, and the count loses its word.
  private func controls(_ layout: AlbumsLayout, count: Int?) -> some View {
    HStack(spacing: 12) {
      let picker = Picker("Sort", selection: Binding(get: { order }, set: { orderName = $0.name })) {
        ForEach(AlbumOrder.all, id: \.self) { Text($0.title).tag($0) }
      }
      .labelsHidden()
      .fixedSize()
      if layout.pillsFit { picker.pickerStyle(.segmented) } else { picker.pickerStyle(.menu) }
      Spacer(minLength: 12)
      if let count {
        Text(layout.pillsFit ? counted(count, "album") : count.formatted())
          .font(.system(size: 12).monospacedDigit())
          .foregroundStyle(Ink.secondary)
          .lineLimit(1)
      }
    }
    .padding(.bottom, 4)
  }
}

/// A letter, a date or a year over a run of a browser, in the page's colour.
struct BrowserHeading: View {
  @Environment(Theme.self) private var theme
  let title: String
  let isLetter: Bool

  var body: some View {
    Group {
      if isLetter { Text(title).font(.system(size: 13, weight: .semibold)) } else { CapsHeading(title) }
    }
    .foregroundStyle(theme.text)
    .frame(maxWidth: .infinity, alignment: .leading)
    .padding(.top, 14)
    .padding(.bottom, 4)
    .accessibilityAddTraits(.isHeader)
  }
}

/// The grid of a page so many points wide.
struct AlbumsLayout: Equatable {
  private static let leastGap: CGFloat = 16
  private static let leastTile: CGFloat = 128
  /// A tile grows in such steps and the gaps take the rest, so most steps of a resize leave the covers alone.
  private static let step: CGFloat = 8

  let margin: CGFloat
  let columns: Int
  let tile: CGFloat
  let gap: CGFloat
  /// The five orders fit beside the count, measured from their words.
  let pillsFit: Bool

  init(width: CGFloat, count: Int) {
    margin = PageMetrics.margin(width: width)
    let content = max(width - 2 * margin, 200)
    columns = max(2, Int((content + Self.leastGap) / (Self.leastTile + Self.leastGap)))
    let gaps = CGFloat(columns - 1)
    tile = ((content - gaps * Self.leastGap) / CGFloat(columns) / Self.step).rounded(.down) * Self.step
    gap = (content - CGFloat(columns) * tile) / gaps
    let font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
    func measured(_ text: String) -> CGFloat { (text as NSString).size(withAttributes: [.font: font]).width }
    let pills = AlbumOrder.all.map { measured($0.title) + 24 }.reduce(0, +)
    // Room for four digits at least: Recently Played's count is not known before its whole list, and the sort control
    // must not change its form then.
    pillsFit = pills + 24 + measured(counted(max(count, 9_999), "album")) + 16 <= content
  }
}
