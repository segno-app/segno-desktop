import AppKit
import SwiftUI

/// About and Sign Out in the app's own menu, the way back to a closed window in Window, and the diagnostics in Help
/// (REQ-MAC-06, REQ-MAC-08).
struct AppCommands: Commands {
  let model: AppModel

  var body: some Commands {
    CommandGroup(replacing: .appInfo) {
      Button("About \(model.names.app)", action: about)
    }
    CommandGroup(before: .appTermination) {
      SignOutButton(model: model)
      Divider()
    }
    CommandGroup(before: .windowList) {
      Button(model.names.app) { model.window.show() }
        .keyboardShortcut("0")
    }
    // There is no help book.
    CommandGroup(replacing: .help) {
      Button("Copy Diagnostics") { Diagnostics(model).copy(to: .general) }
    }
  }

  /// macOS's own panel, with what it does not know by itself.
  private func about() {
    NSApp.orderFrontStandardAboutPanel(options: [.credits: Self.credits(Diagnostics(model).about)])
    NSApp.activate()
  }

  private static func credits(_ lines: [Diagnostics.Line]) -> NSAttributedString {
    let middle = NSMutableParagraphStyle()
    middle.alignment = .center
    middle.paragraphSpacing = 3
    let font = NSFont.systemFont(ofSize: NSFont.smallSystemFontSize)
    let text = NSMutableAttributedString()
    for line in lines {
      let color = NSColor.secondaryLabelColor
      text.append(NSAttributedString(string: "\(line.label): ", attributes: [.foregroundColor: color]))
      text.append(NSAttributedString(string: "\(line.value)\n", attributes: [.foregroundColor: NSColor.labelColor]))
    }
    text.addAttributes([.font: font, .paragraphStyle: middle], range: NSRange(location: 0, length: text.length))
    return text
  }
}
