import SwiftUI

/// Asks for the playlist's name. It is selected, so typing replaces it.
struct SaveQueueSheet: View {
  @Environment(\.dismiss) private var dismiss
  @Bindable var queue: SaveQueue
  @State private var selection: TextSelection?
  @FocusState private var isFocused: Bool

  var body: some View {
    Form {
      Section {
        TextField("Name", text: $queue.name, selection: $selection)
          .focused($isFocused)
          .onSubmit(save)
      } header: {
        Text("Save Queue as Playlist").font(.headline)
        Text(queue.summary).foregroundStyle(.secondary).accessibilityLabel(queue.spokenSummary)
      }
    }
    .formStyle(.grouped)
    .disabled(queue.isSaving)
    .frame(width: 420)
    .fixedSize(horizontal: false, vertical: true)
    .toolbar {
      ToolbarItem(placement: .cancellationAction) {
        // Segno may still save it, so there is nothing to cancel then.
        Button("Cancel") { dismiss() }.disabled(queue.isSaving)
      }
      ToolbarItem(placement: .confirmationAction) { Button("Save", action: save).disabled(!queue.canSave) }
    }
    .interactiveDismissDisabled(queue.isSaving)
    .defaultFocus($isFocused, true)
    .onAppear { selection = TextSelection(range: queue.name.startIndex..<queue.name.endIndex) }
    .onChange(of: queue.isDone) { dismiss() }
    .alert(
      "Couldn't Save the Playlist",
      isPresented: Binding(get: { queue.failure != nil }, set: { if !$0 { queue.failure = nil } })
    ) {
      Button("OK", role: .cancel) {}
      Button("Try Again", action: save)
    } message: {
      Text(queue.failure ?? "")
    }
  }

  private func save() { Task { await queue.save() } }
}
