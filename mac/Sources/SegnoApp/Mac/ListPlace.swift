import Observation
import SwiftUI

extension View {
  /// What is in view of a list stays where it is when rows come, go or move, also above it (REQ-QUE-03). SwiftUI's list
  /// keeps only the distance from its start. `rows` is read when it is about to change, and observed.
  func keepsPlace<Row: Hashable>(of rows: @escaping @MainActor () -> [Row]) -> some View {
    background(ListPlaceKeeper(rows: rows))
  }
}

enum ListPlace {
  /// How far to scroll so that a row of those in view stands where it stood. The least of all: where only some of them moved,
  /// the others stay. At the start of the list it stays at the start.
  static func shift<Row: Hashable>(from before: [Row: CGFloat], to after: [Row: CGFloat]) -> CGFloat {
    before.compactMap { row, top in after[row].map { $0 - top } }.min { abs($0) < abs($1) } ?? 0
  }

  /// Whether a list goes along to the next song: it does with somebody who saw the one before, unless the next one is fully
  /// in sight already. All are seen from the list's top; `shown` is where a row is whole.
  static func goesAlong(from last: ClosedRange<CGFloat>, to next: ClosedRange<CGFloat>, shown: ClosedRange<CGFloat>)
    -> Bool
  {
    let sawLast = last.upperBound > shown.lowerBound && last.lowerBound < shown.upperBound
    return sawLast && !(next.lowerBound >= shown.lowerBound - 1 && next.upperBound <= shown.upperBound + 1)
  }
}

/// Where the rows of the list are in front of it (`.background { sight }`). SwiftUI only knows that by the heights it guesses
/// for rows that were not shown yet.
@MainActor
final class ListSight {
  fileprivate weak var view: NSView?

  var height: CGFloat { view?.listAround?.visibleRect.height ?? 0 }

  /// Seen from the list's top. Of a row far away only a guess, but never one in sight.
  func place(of row: Int) -> ClosedRange<CGFloat>? {
    guard let table = view?.listAround, 0..<table.numberOfRows ~= row else { return nil }
    let place = table.rect(ofRow: row).offsetBy(dx: 0, dy: -table.visibleRect.minY)
    return place.minY...place.maxY
  }
}

struct ListSightFinder: NSViewRepresentable {
  let sight: ListSight

  func makeNSView(context: Context) -> NSView {
    let view = NSView()
    sight.view = view
    return view
  }

  func updateNSView(_ view: NSView, context: Context) {}
}

private struct ListPlaceKeeper<Row: Hashable>: NSViewRepresentable {
  let rows: @MainActor () -> [Row]

  func makeNSView(context: Context) -> Keeper<Row> { Keeper(rows) }

  func updateNSView(_ view: Keeper<Row>, context: Context) {
    _ = rows()
    view.needsLayout = true
  }
}

private final class Keeper<Row: Hashable>: NSView {
  private let rows: @MainActor () -> [Row]
  /// Where the rows in view stood before a change that the list has not shown yet.
  private var before: [Row: CGFloat]?

  init(_ rows: @escaping @MainActor () -> [Row]) {
    self.rows = rows
    super.init(frame: .zero)
    watch()
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { nil }

  override func hitTest(_ point: NSPoint) -> NSView? { nil }

  private func watch() {
    withObservationTracking {
      _ = rows()
    } onChange: { [weak self] in
      // Before the change, on the actor that makes it.
      MainActor.assumeIsolated { self?.changes() }
    }
  }

  private func changes() {
    if before == nil, let table {
      let rows = rows()
      let range = (Range(table.rows(in: table.visibleRect)) ?? 0..<0).clamped(to: rows.indices)
      before = Dictionary(uniqueKeysWithValues: range.map { (rows[$0], table.rect(ofRow: $0).minY) })
    }
    Task { [weak self] in self?.watch() }
  }

  override func layout() {
    super.layout()
    guard let old = before, let table, let clip = table.superview as? NSClipView else { return }
    before = nil
    // At rest at its start, a list shows what comes there.
    guard clip.bounds.minY > -clip.contentInsets.top + 1 else { return }
    let rows = rows().prefix(table.numberOfRows).enumerated().filter { old[$1] != nil }
    let after = Dictionary(uniqueKeysWithValues: rows.map { ($1, table.rect(ofRow: $0).minY) })
    let shift = ListPlace.shift(from: old, to: after)
    guard abs(shift) >= 1 else { return }
    clip.scroll(to: clip.constrainBoundsRect(clip.bounds.offsetBy(dx: 0, dy: shift)).origin)
    table.enclosingScrollView?.reflectScrolledClipView(clip)
  }

  private var table: NSTableView? { listAround }
}

extension NSView {
  /// The table of the list that this is the background of.
  fileprivate var listAround: NSTableView? {
    func search(_ view: NSView) -> NSTableView? {
      view as? NSTableView ?? view.subviews.lazy.compactMap(search).first
    }
    var place = superview
    while let view = place {
      if let table = search(view) { return table }
      place = view.superview
    }
    return nil
  }
}
