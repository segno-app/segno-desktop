# Changelog

All three apps share one version number. Each entry says which of them it is about, unless it is all.
The number in `Cargo.toml` is raised to that of the next release just before it.

## 0.4.1 (not released yet)

- What you add to the queue is played in the order in which you added it, also when Segno takes longer to read one of the albums.
- When a device can't play the music it was given, the music stays on the device where it was.
- The app says when its version and the server's don't fit together, and which of the two needs an update.
- After another device has changed the queue, the mark for the playing song stays on the right song.
- **Mac:** When something you press fails, only that goes back. Other changes to the queue that are still on their way stay as you made them.
- **Linux:** With a DJ, a message about something else no longer lets Skip Album and Dislike be pressed again too early.
- **Windows:** The heading of an album in the queue no longer fades out and in when songs are added, moved or removed below it.

## 0.4.0

The first public version of Segno for Linux, Windows and Mac.

- Browse artists, albums and playlists, and search them.
- Play without a gap between the songs of an album, with the loudness values of your server.
- One live queue for all your devices: see what plays, take it over, or play on another one.
- DJs, ratings, and earlier queues to go on with.

It needs a server with [Segno](https://github.com/segno-app/segno) 0.42.0 or newer.

**Known limits**

- Segno for Linux needs Ubuntu 26.04 or another system with GTK 4.20 and libadwaita 1.9.
- Segno for Mac needs macOS 26 and Apple silicon.
- On Linux, AAC songs have a pause of up to 23 ms between them.
- The Windows installer and the Mac app are not signed by a known developer, so the system warns before the first start.
