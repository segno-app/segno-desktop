import AppKit
import SegnoClient

/// Pictures of the window for test runs, which leave the screen, the mouse and the keyboard to the user: `name.want` in the
/// folder `SEGNO_APP_PICTURES` becomes `name.png`. The app draws them itself, so macOS does not ask about screen recording.
///
/// The file may be empty, or hold steps that come first, one on each line:
///
///     size 600 700          the window
///     section albums        or home, artists
///     grouped no            or yes: the artist page in sections
///     order released        of Albums: added, released, bestNew, played, title
///     album 3               the third album of that order, or an album's id
///     artist 2              the second artist of the Artists page, or an artist's id
///     playlist 1            the first playlist of Home, or a playlist's id
///     next, previous        album of the artist
///     back, forward, refresh
///     play 2, pause         the album that is shown from its second song
///     seek 95               seconds, in the song that plays
///     volume 0.3            0 mutes
///     station liked         a DJ, by its id
///     dislike               the album that the DJ plays
///     playon Pixel 9        a device, by its name
///     search some words     what is in the search field; nothing ends the search
///     submit                Return in the search field
///     showall artists       or albums: the whole list of the search's matches
///     scroll 900            the largest list that is shown, in points from its top
///     select 4              the row of the list, counted from 0
///     queue hidden          or shown
///     add 3                 the third album of `order`, or an album's id, to the end of the queue
///     jump 5                the fifth song of the queue
///     mark 3 5              the queue's third to fifth song are selected
///     remove 3 5            those songs
///     move 3 5 1            those songs, before the first
///     new                   an empty queue
///     earlier 2             the second one of the Queues popover
///     save                  the sheet for the playlist's name
///     playing shown         or hidden: Now Playing
///     itself off            or on: whether it opens by itself
///     unfold                the volume in its toolbar
///     wait 500              milliseconds, before the next step
///
/// The picture is taken when the window has had a second to settle.
@MainActor
struct TestPictures {
  let folder: URL
  let model: AppModel

  func watch() {
    Task {
      while true {
        try? await Task.sleep(for: .milliseconds(200))
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        for want in files where want.pathExtension == "want" {
          do {
            let steps = try String(contentsOf: want, encoding: .utf8).split(separator: "\n")
            for step in steps { await take(step.split(separator: " ").map(String.init)) }
            if !steps.isEmpty { try await Task.sleep(for: .seconds(1)) }
            // Nobody sees the window of a silent run, so its time stands still.
            model.music?.position.look()
            try await Task.sleep(for: .milliseconds(50))
            try picture()?.write(to: want.deletingPathExtension().appendingPathExtension("png"))
            try FileManager.default.removeItem(at: want)
          } catch {
            Log.failed("a picture", error)
          }
        }
      }
    }
  }

  private var window: NSWindow? { NSApp.windows.first(where: \.canBecomeMain) }

  private func take(_ words: [String]) async {
    let word = words.count > 1 ? words[1] : ""
    let number = Double(word) ?? 0
    switch words.first {
    case "size":
      window?.setContentSize(NSSize(width: number, height: words.count > 2 ? Double(words[2]) ?? 0 : 0))
    case "section":
      LibrarySection.switchable.first { "\($0)" == word }.map { model.navigation.select($0) }
    case "grouped": UserDefaults.standard.set(word == "yes", forKey: Discography.groupedKey)
    case "order": UserDefaults.standard.set(word, forKey: AlbumsPage.orderKey)
    case "album": model.navigation.open(.album(album(word)))
    case "artist": model.navigation.open(.artist(artist(word)))
    case "playlist": model.navigation.open(.playlist(playlist(word)))
    case "next": neighbour(1)
    case "previous": neighbour(-1)
    case "back": model.navigation.back()
    case "forward": model.navigation.forward()
    case "refresh": model.music?.refresh()
    case "play":
      if case .album(let stub) = model.navigation.path.last {
        model.music?.play(album: stub.id, from: UInt32(number) - 1)
      }
    case "pause": model.music?.pause()
    case "seek": model.music?.seek(to: UInt64(number * 1_000))
    case "volume": model.music?.setVolume(number, isMuted: number == 0)
    case "station":
      await model.music?.readStations()
      model.music?.player.stations.value?.first { $0.id == word }.map { model.music?.choose($0) }
    case "dislike": model.music?.dislikeAlbum()
    case "playon":
      let name = words.dropFirst().joined(separator: " ")
      model.music?.players.first { $0.name == name }.map { model.music?.move(to: $0) }
    case "search": model.search.query = words.dropFirst().joined(separator: " ")
    case "submit": model.search.submit()
    case "showall": model.navigation.open(.searchAll(word == "songs" ? .songs : word == "albums" ? .albums : .artists))
    case "scroll": list?.contentView.scroll(to: NSPoint(x: 0, y: number - (list?.contentInsets.top ?? 0)))
    case "select":
      (list?.documentView as? NSTableView)?.selectRowIndexes([Int(number)], byExtendingSelection: false)
    case "queue": model.queueColumn.isShown = word == "shown"
    case "add": model.music?.addToQueue(album: album(word).id)
    case "jump": queued(words, 1).first.map { model.music?.jump(to: $0) }
    case "mark":
      let rows = queued(words, 2).compactMap { id in model.music?.queue.rows.rows.firstIndex { $0.id == .song(id) } }
      queueTable?.selectRowIndexes(IndexSet(rows), byExtendingSelection: false)
    case "remove": model.music?.remove(queued: Set(queued(words, 2)))
    case "move":
      let place = words.count > 3 ? Int(words[3]) : nil
      model.music?.move(queued: Set(queued(words, 2)), before: place.flatMap { queued(["", "\($0)"], 1).first })
    case "new": model.music?.startQueue()
    case "earlier":
      let queues = model.music?.queues ?? []
      if queues.indices.contains(Int(number) - 1) { model.music?.choose(queues[Int(number) - 1]) }
    case "save": model.queueColumn.saves = model.music.flatMap { SaveQueue($0) }
    case "playing": if model.nowPlaying.isShown != (word == "shown") { model.nowPlaying.toggle() }
    case "itself": model.nowPlaying.opensItself = word == "on"
    case "unfold": model.nowPlaying.showsVolume = true
    case "wait": try? await Task.sleep(for: .milliseconds(Int(number)))
    default: Log.note("no such step for a picture: \(words.joined(separator: " "))")
    }
  }

  /// The songs of the queue from the place in the first word to that in the second, counted from 1.
  private func queued(_ words: [String], _ count: Int) -> [Int] {
    let ids = model.music?.queue.rows.ids ?? []
    let places = words.dropFirst().prefix(count).compactMap { Int($0) }
    guard let first = places.first, let last = places.last, 1...max(ids.count, 1) ~= first, first <= last else {
      return []
    }
    return Array(ids[(first - 1)..<min(last, ids.count)])
  }

  private func album(_ word: String) -> AlbumStub {
    let order = AlbumOrder(name: UserDefaults.standard.string(forKey: AlbumsPage.orderKey) ?? "")
    let albums = model.music?.pages[albums: order].value?.flatMap(\.albums) ?? []
    guard let place = Int(word), albums.indices.contains(place - 1) else { return AlbumStub(id: word) }
    return AlbumStub(albums[place - 1])
  }

  private func artist(_ word: String) -> ArtistStub {
    let artists = model.music?.pages.allArtists.value ?? []
    guard let place = Int(word), artists.indices.contains(place - 1) else { return ArtistStub(id: word, name: "") }
    return ArtistStub(artists[place - 1])
  }

  private func playlist(_ word: String) -> PlaylistStub {
    let lists = model.music?.pages.playlists.value ?? []
    guard let place = Int(word), lists.indices.contains(place - 1) else { return PlaylistStub(id: word) }
    return PlaylistStub(lists[place - 1])
  }

  private func neighbour(_ direction: Int) {
    guard case .album(let stub) = model.navigation.path.last, let pages = model.music?.pages,
      let page = pages[album: stub.id].value, let artist = page.album.artist,
      let album = page.neighbour(
        direction, in: pages[artist: artist.id].value,
        grouped: UserDefaults.standard.object(forKey: Discography.groupedKey) as? Bool ?? true)
    else { return Log.note("no such album beside this one") }
    model.navigation.switchAlbum(to: AlbumStub(album), direction: direction)
  }

  private var lists: [NSScrollView] {
    func lists(_ view: NSView) -> [NSScrollView] {
      view.isHiddenOrHasHiddenAncestor
        ? [] : (view as? NSScrollView).map { [$0] } ?? view.subviews.flatMap(lists)
    }
    return window?.contentView.map(lists) ?? []
  }

  private var list: NSScrollView? {
    lists.max { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }
  }

  /// The one at the window's right edge.
  private var queueTable: NSTableView? {
    lists.compactMap { $0.documentView as? NSTableView }.max {
      $0.convert($0.bounds, to: nil).maxX < $1.convert($1.bounds, to: nil).maxX
    }
  }

  /// What macOS draws from the pixels behind it, and an app cannot draw itself: with it the picture stays empty.
  private static func glass(in view: NSView) -> [NSView] {
    guard !view.isHidden else { return [] }
    let isGlass =
      view.layer?.className == "CABackdropLayer" || ["NSScrollPocket", "NSToolbarPlatterView"].contains(view.className)
    return isGlass ? [view] : view.subviews.flatMap(glass)
  }

  private static func columns(in view: NSView) -> [NSGlassEffectView] {
    if let glass = view as? NSGlassEffectView { return glass.frame.height > 200 ? [glass] : [] }
    return view.isHidden ? [] : view.subviews.flatMap(columns)
  }

  /// SwiftUI's own glass has no view. The layer that cuts it out would cut away the whole picture.
  private static func glass(in layer: CALayer) -> [CALayer] {
    let isGlass = layer.className == "CABackdropLayer" || layer.compositingFilter as? String == "destIn"
    return layer.isHidden ? [] : isGlass ? [layer] : (layer.sublayers ?? []).flatMap(glass)
  }

  private func picture() -> Data? {
    // The frame view, for the title bar too.
    guard let view = window?.contentView?.superview,
      let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds)
    else { return nil }
    // The queue column lies on glass, so it is drawn by itself.
    let columns = Self.columns(in: view).compactMap { column in column.contentView.map { (column, $0) } }
    let glass = Self.glass(in: view) + columns.map(\.0)
    for part in glass { part.isHidden = true }
    let layers = view.layer.map(Self.glass) ?? []
    CATransaction.setDisableActions(true)
    for part in layers { part.isHidden = true }
    defer {
      for part in glass { part.isHidden = false }
      for part in layers { part.isHidden = false }
    }
    view.cacheDisplay(in: view.bounds, to: bitmap)
    for (column, content) in columns {
      column.isHidden = false
      guard let part = content.bitmapImageRepForCachingDisplay(in: content.bounds) else { continue }
      let inner = Self.glass(in: content)
      for part in inner { part.isHidden = true }
      let innerLayers = content.layer.map(Self.glass) ?? []
      for part in innerLayers { part.isHidden = true }
      content.cacheDisplay(in: content.bounds, to: part)
      for part in inner { part.isHidden = false }
      for part in innerLayers { part.isHidden = false }
      NSGraphicsContext.saveGraphicsState()
      NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
      part.draw(
        in: content.convert(content.bounds, to: nil), from: .zero, operation: .sourceOver, fraction: 1,
        respectFlipped: false, hints: nil)
      NSGraphicsContext.restoreGraphicsState()
    }
    return bitmap.representation(using: .png, properties: [:])
  }
}
