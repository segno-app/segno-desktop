import SwiftUI

/// Server, user and password for a device token. The password goes to Segno once and is kept nowhere (REQ-SES-01).
struct SignInPage: View {
  let model: AppModel

  private enum Field {
    case server, user, password
  }

  @State private var server = ""
  @State private var user = ""
  @State private var password = ""
  @FocusState private var focus: Field?

  private var isComplete: Bool { !server.isEmpty && !user.isEmpty && !password.isEmpty }

  var body: some View {
    VStack(spacing: 4) {
      Image(nsImage: NSApp.applicationIconImage)
        .resizable()
        .frame(width: 96, height: 96)
        .padding(.bottom, 6)
        .accessibilityHidden(true)
      Text("Welcome to \(model.names.app)").font(.title.bold())
      Text("Sign in to your Segno server.").foregroundStyle(.secondary)
      Form {
        TextField("Server Address", text: $server, prompt: Text(verbatim: "https://music.example:7440"))
          .focused($focus, equals: .server)
        TextField("User Name", text: $user)
          .focused($focus, equals: .user)
        SecureField("Password", text: $password)
          .focused($focus, equals: .password)
      }
      .formStyle(.grouped)
      .scrollContentBackground(.hidden)
      .autocorrectionDisabled()
      .scrollDisabled(true)
      .fixedSize(horizontal: false, vertical: true)
      .disabled(model.isSigningIn)
      if let wait = model.networkWait {
        note(Words.of(wait: wait), icon: Image(systemName: "network").foregroundStyle(.secondary))
      } else if let message = model.message {
        note(message, icon: Image(systemName: "exclamationmark.triangle").foregroundStyle(Color.failure))
      }
      Button(action: signIn) {
        Text("Sign In")
          .opacity(model.isSigningIn ? 0 : 1)
          .overlay { if model.isSigningIn { ProgressView().controlSize(.small) } }
          .frame(minWidth: 120)
      }
      .keyboardShortcut(.defaultAction)
      .buttonStyle(.borderedProminent)
      .tint(FirstGlow.color)
      .controlSize(.large)
      .disabled(!isComplete || model.isSigningIn)
      if model.networkWait != nil {
        Button("Cancel", role: .cancel) { model.cancelSignIn() }
          .keyboardShortcut(.cancelAction)
          .controlSize(.large)
          .padding(.top, 8)
      }
    }
    .frame(width: 440)
    .onChange(of: model.networkWait) { _, wait in if let wait { speak(Words.of(wait: wait)) } }
    .onAppear {
      server = model.settings.lastAddress
      user = model.settings.lastUser
      focus = server.isEmpty ? .server : user.isEmpty ? .user : .password
    }
  }

  private func note(_ text: String, icon: some View) -> some View {
    Label {
      Text(text)
    } icon: {
      icon
    }
    .fixedSize(horizontal: false, vertical: true)
    .padding(.horizontal, 20)
    .padding(.bottom, 16)
  }

  private func signIn() {
    Task {
      await model.signIn(server: server, user: user, password: password)
      // Once the fields take the keyboard again.
      await Task.yield()
      guard let message = model.message else {
        // Cancelled, unless the page is gone.
        focus = .server
        return
      }
      focus = Words.aboutAddress.contains(message) ? .server : .password
      speak(message)
    }
  }

  private func speak(_ text: String) {
    var spoken = AttributedString(text)
    // Else the field that takes the keyboard is read instead.
    spoken.accessibilitySpeechAnnouncementPriority = .high
    AccessibilityNotification.Announcement(spoken).post()
  }
}
