import SegnoClient
import SwiftUI

/// The run that plays, beside the cover: a header that stands, and under it the rows of the queue.
struct UpNextList: View {
  /// The song that plays, and the rows.
  private struct Run: Equatable {
    let current: Int?
    let rows: [QueueRowID]
  }

  @Environment(Music.self) private var music
  @Environment(QueueColumn.self) private var column
  @Environment(NowPlaying.self) private var nowPlaying
  let list: UpNext
  /// With its stars, for an album.
  let album: Album?
  let link: AlbumStub?
  @State private var selection = QueueSelection()
  @State private var sight = ListSight()
  /// Under the header.
  @State private var height: CGFloat = 0

  var body: some View {
    let queue = music.queue
    let fit = UpNextFit(list.rows, height: height == 0 ? 0 : height - 2 * UpNextMetrics.listInset - 2)
    let end = endRoom(fit)
    ScrollViewReader { proxy in
      VStack(alignment: .leading, spacing: 0) {
        UpNextHeader(list: list, album: album, link: link)
          // Over the inset that the list has by itself.
          .padding(.bottom, UpNextMetrics.headerGap - UpNextMetrics.listInset)
        QueueTable(
          headers: list.headers, hasEndRow: end > 0, selection: selection, rowIDs: { music.upNext().rows.map(\.id) }
        ) {
          Rows(list: list, fit: fit, selection: selection)
          // A row, because a list in this style ignores a margin at its end.
          if end > 0 {
            Color.clear.frame(height: max(0, end - UpNextMetrics.rowExtra)).selectionDisabled().accessibilityHidden(
              true)
          }
        }
        .scrollIndicators(.never)
        .scrollDisabled(!fit.scrolls)
        .background { ListSightFinder(sight: sight) }
        .mask { UpNextFades(isOn: fit.scrolls) }
        .padding(.top, fit.scrolls ? UpNextMetrics.scrollGap : 0)
        // Outside that gap, so that whether it scrolls does not change what fits.
        .onGeometryChange(for: CGFloat.self) {
          $0.size.height.rounded(.down)
        } action: {
          height = $0
        }
      }
      .onChange(of: fit.scrolls) { showCurrent(proxy) }
      .onChange(of: Run(current: queue.current, rows: list.rows.map(\.id))) { last, run in
        // What is not in the list any more is not selected: ⌫ would remove it unseen.
        if run.rows != last.rows { selection.keep(list.songs) }
        if run.current != last.current, goesAlong(from: last, to: run) { showCurrent(proxy) }
      }
      .onChange(of: queue.arrivals) { showCurrent(proxy) }
      .onChange(of: column.currentRequests) { showCurrent(proxy, isAnimated: true) }
    }
    .onAppear {
      nowPlaying.showsList = true
      nowPlaying.clearSelection = {
        defer { selection.songs = [] }
        return !selection.isEmpty
      }
    }
    .onDisappear { (nowPlaying.showsList, nowPlaying.clearSelection) = (false, { false }) }
  }

  private struct Rows: View {
    @Environment(Music.self) private var music
    let list: UpNext
    let fit: UpNextFit
    let selection: QueueSelection

    var body: some View {
      let queue = music.queue
      let numbers = UpNextMetrics.numbers(digits: list.digits)
      QueueDropRows(rows: list.rows, target: list.target) { index, row in
        UpNextRow(row: row, selection: selection, numbers: numbers)
          .frame(height: fit.heights[index] - UpNextMetrics.rowExtra)
          .dragsRow(moves: true) { selection.drag(row, of: queue.rows) }
      }
    }
  }

  /// Where the rows are when it scrolls.
  private var room: CGFloat { height - UpNextMetrics.scrollGap - 2 * UpNextMetrics.listInset }

  private func endRoom(_ fit: UpNextFit) -> CGFloat {
    fit.scrolls
      ? fit.endRoom(
        in: room, clear: UpNextMetrics.bottomFade - UpNextMetrics.listInset, least: UpNextMetrics.leastRow) : 0
  }

  /// To every new run, and within one with whoever is where the music is.
  private func goesAlong(from last: Run, to run: Run) -> Bool {
    guard let old = last.current, let new = run.current, last.rows.contains(.song(new)),
      let from = last.rows.firstIndex(of: .song(old)).flatMap(sight.place),
      let to = run.rows.firstIndex(of: .song(new)).flatMap(sight.place)
    else { return true }
    let top = UpNextMetrics.listInset
    return ListPlace.goesAlong(from: from, to: to, shown: top...max(top, sight.height - UpNextMetrics.bottomFade))
  }

  /// A third down. The row that comes to the top rests where the first one does, below the fade.
  private func showCurrent(_ proxy: ScrollViewProxy, isAnimated: Bool = false) {
    Task {
      // Rows that just came are laid out first.
      await Task.yield()
      let fit = UpNextFit(list.rows, height: height - 2 * UpNextMetrics.listInset - 2)
      guard fit.scrolls, let current = music.queue.current,
        let place = list.rows.firstIndex(where: { $0.id == .song(current) })
      else { return }
      let top = max(0, place - Int(room / fit.song / 3))
      let all = height - UpNextMetrics.scrollGap
      let anchor = UnitPoint(x: 0.5, y: UpNextMetrics.listInset / max(1, all - fit.heights[top]))
      withAnimation(isAnimated ? .default : nil) { proxy.scrollTo(list.rows[top].id, anchor: anchor) }
      // The list guesses the height of rows that it has not shown yet, and is off by what it guessed wrong.
      guard !isAnimated else { return }
      await Task.yield()
      proxy.scrollTo(list.rows[top].id, anchor: anchor)
    }
  }
}

private struct UpNextRow: View {
  let row: QueueRow
  let selection: QueueSelection
  let numbers: CGFloat

  var body: some View {
    let isSelected = selection.contains(row.songs)
    // One view, whichever it is. So the list does not have to draw the rows that cannot be seen to count them.
    ZStack {
      switch row.content {
      // It is the header above the list.
      case .album: EmptyView()
      case .disc(let disc):
        DiscHeading(disc: disc, isSmall: true, ink: Ink.row(Ink.tertiary, isSelected: isSelected))
          .frame(maxHeight: .infinity, alignment: .bottom)
      case .song(let song):
        QueueSongRow(song: song, isSelected: isSelected, look: .nowPlaying, numberWidth: numbers)
          .onHover { selection.pointer.moved($0, over: song.id) }
      case .single(let song):
        QueueSingleRow(song: song, isSelected: isSelected, look: .nowPlaying)
          .onHover { selection.pointer.moved($0, over: song.id) }
      }
    }
  }
}

/// "ALBUM", "The Glorious Burden", "2004 · 12 songs · 1h 18m" with the stars, and a hairline.
private struct UpNextHeader: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  @Environment(\.displayScale) private var displayScale
  let list: UpNext
  let album: Album?
  let link: AlbumStub?

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      heading
      facts
        .padding(.top, list.name == nil ? UpNextMetrics.labelGap : UpNextMetrics.titleGap)
        .padding(.bottom, UpNextMetrics.factsGap)
      Rectangle().fill(.white.opacity(0.1)).frame(height: 1 / displayScale).accessibilityHidden(true)
    }
    .padding(.leading, UpNextMetrics.rowLeading)
    .padding(.trailing, UpNextMetrics.rowTrailing)
    .padding(.top, -UpNextMetrics.labelInset)
  }

  private var heading: some View {
    VStack(alignment: .leading, spacing: UpNextMetrics.labelGap) {
      // "Album" may turn into "EP" once the album was read.
      Text(list.word.uppercased())
        .font(.system(size: 11, weight: .semibold))
        .tracking(1.1)
        .foregroundStyle(.secondary)
        .contentTransition(.opacity)
        .animation(.easeInOut(duration: 0.2), value: list.word)
      if let name = list.name {
        let title = Text(name)
          .font(.system(size: 20, weight: .semibold))
          .foregroundStyle(Ink.primary)
          .lineLimit(2)
          .fixedSize(horizontal: false, vertical: true)
        if let link {
          Button {
            navigation.open(.album(link))
          } label: {
            title
          }
          .buttonStyle(.plain)
          .focusEffectDisabled()
          .help("Show \(name)")
        } else {
          title.help(name)
        }
      }
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel([list.word, list.name].compactMap(\.self).joined(separator: ", "))
    .accessibilityAddTraits(.isHeader)
    .accessibilityActions {
      if let link { Button("Show Album") { navigation.open(.album(link)) } }
    }
  }

  private var facts: some View {
    HStack(alignment: .firstTextBaseline, spacing: 12) {
      ViewThatFits(in: .horizontal) {
        Text(line(list.year.map(String.init), list.facts))
        Text(list.facts).fixedSize()
      }
      .font(.system(size: 12))
      .foregroundStyle(.secondary)
      .lineLimit(1)
      Spacer(minLength: 0)
      if let album {
        RatingStars(rating: music.rating(of: album), size: 13) { music.rate(album, $0) }.fixedSize()
      }
    }
  }
}

/// Rows that scroll out go softly: clear where the list begins, whole where a row rests.
private struct UpNextFades: View {
  let isOn: Bool

  var body: some View {
    let edge = isOn ? Color.clear : .black
    VStack(spacing: 0) {
      LinearGradient(
        stops: [.init(color: edge, location: 0.5), .init(color: .black, location: 1)], startPoint: .top,
        endPoint: .bottom
      )
      .frame(height: UpNextMetrics.topFade)
      Color.black
      LinearGradient(colors: [.black, edge], startPoint: .top, endPoint: .bottom)
        .frame(height: UpNextMetrics.bottomFade)
    }
  }
}
