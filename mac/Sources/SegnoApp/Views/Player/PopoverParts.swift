import SwiftUI

// What the popovers of the player and the toolbar share: a title over a list of rows.

/// The system's headline and subheadline.
struct PopoverTitle: View {
  let title: String
  var line: String?

  var body: some View {
    VStack(alignment: .leading, spacing: 2) {
      Text(title).font(.headline)
      if let line { Text(line).font(.subheadline).foregroundStyle(.secondary) }
    }
    .padding(.horizontal, 16)
    .padding(.top, 12)
    .frame(maxWidth: .infinity, alignment: .leading)
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(.isHeader)
  }
}

/// The rows, by their ids. A click on one is its button. The arrow keys select one, and Return does what its click does.
/// It gets a height, because a List in a popover has none of its own.
struct PopoverList<Content: View>: View {
  /// Above and below the rows, by the inset style.
  private static var margin: CGFloat { 10 }

  let rows: Int
  let rowHeight: CGFloat
  /// With more rows it scrolls.
  var mostRows = 8
  /// Not when there is another list above it.
  var takesFocus = true
  let choose: (String) -> Void
  @ViewBuilder let content: Content
  @State private var selection: String?
  /// Otherwise the keys would go to the window beneath.
  @FocusState private var isFocused: Bool

  var body: some View {
    List(selection: $selection) { content }
      .focused($isFocused)
      .onAppear { isFocused = takesFocus }
      .listStyle(.inset)
      .scrollContentBackground(.hidden)
      .environment(\.defaultMinListRowHeight, rowHeight)
      .contextMenu(forSelectionType: String.self) { _ in
      } primaryAction: { ids in
        ids.first.map(choose)
      }
      .frame(height: CGFloat(min(rows, mostRows)) * rowHeight + 2 * Self.margin)
      .scrollDisabled(rows <= mostRows)
  }
}

/// A row that is one button, with a plate under the pointer. Made here, because a popover has no button that looks like a
/// menu's item.
struct PopoverRow<Content: View>: View {
  let action: () -> Void
  @ViewBuilder let content: Content
  @State private var isHovered = false

  var body: some View {
    Button(action: action) {
      content
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .contentShape(.rect)
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .background {
      if isHovered { RoundedRectangle(cornerRadius: 8).fill(.white.opacity(0.06)).padding(.horizontal, -6) }
    }
    .onHover { isHovered = $0 }
    .listRowSeparator(.hidden)
    .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16))
  }
}
