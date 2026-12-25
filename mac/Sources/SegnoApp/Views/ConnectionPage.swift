import SwiftUI

/// Before the library: Segno is being reached, or why it cannot be (REQ-SES-08).
struct ConnectionPage: View {
  let model: AppModel
  let music: Music

  var body: some View {
    if let reason = Words.unreachable(music.connection, music.versions) {
      ContentUnavailableView {
        Label("Can’t Connect to Server", systemImage: "wifi.exclamationmark")
      } description: {
        Text("\(music.account.host)\n\(reason)")
      } actions: {
        Button("Try Again", action: music.tryAgain)
          .keyboardShortcut(.defaultAction)
        SignOutButton(model: model)
      }
    } else {
      ProgressView("Connecting to \(music.account.host)…").controlSize(.small)
    }
  }
}
