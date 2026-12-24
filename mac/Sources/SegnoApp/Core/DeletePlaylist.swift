import SegnoClient

// Deleting a playlist for good (REQ-BRW-12). Segno cannot bring it back, so the window asks first.

extension Music {
  /// Only the version that the user has seen goes. What plays from it plays on.
  func delete(_ playlist: Playlist, _ navigation: LibraryNavigation) async {
    do {
      if try await core.deletePlaylist(id: playlist.id, version: playlist.version) {
        navigation.leave(.playlist(PlaylistStub(playlist)))
      } else {
        say("The playlist has changed. Try again.")
      }
    } catch {
      say("The playlist could not be deleted: \(Words.of(read: error))")
    }
    // Also after an error: only the answer may be lost. The next try is about what the user sees then.
    refresh()
  }
}
