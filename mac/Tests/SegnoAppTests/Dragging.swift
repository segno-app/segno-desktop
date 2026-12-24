import AppKit
import SegnoClient
import UniformTypeIdentifiers

@testable import SegnoApp

extension NSPasteboard.PasteboardType {
  static let music = Self(UTType.segnoMusic.identifier)
}

/// What the system's list under a SwiftUI `List` would drag and take.
extension NSTableView {
  func drags(row: Int) -> Bool {
    guard let list = self as? NSOutlineView, let item = list.item(atRow: row) else { return false }
    let writer = list.dataSource?.outlineView?(list, pasteboardWriterForItem: item)
    return writer?.writableTypes(for: NSPasteboard(name: .drag)).contains(.music) == true
  }

  var takesMusic: Bool { registeredDraggedTypes.contains(.music) }
}
