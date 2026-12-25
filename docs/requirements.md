# Segno desktop: requirements

What the core `segno-client` and the desktop apps must do, as testable requirements. How they are built is in the
architecture document. Section numbers (§) are Segno's contract,
`api-v1.md`; where a requirement and the contract disagree, the contract wins.

Assumed everywhere: one user, a few devices, about 2,000 albums and 30,000 songs, a home network. Segno for
Linux runs on x86_64 and ARM64 with Ubuntu 26.04 and GNOME 50.

**For** says who meets a requirement: **C** the core, **A** every app, **L** Segno for Linux, **W** Segno for Windows, **M** Segno
for Mac. Segno for Windows runs on Windows 10 22H2 and Windows 11, x86_64 and ARM64. Segno for Mac runs on macOS 26 or newer
on Apple silicon.

**Check** says how a requirement is proven: **T** an automated test without screen, sound or network; **S** a run
against the test server with a second device; **V** a look at the running app or its screenshots; **H** somebody
tries it by hand or by ear.

## 1. Principles

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-P-01 | A | **Native to its desktop.** Each app uses its platform's widgets, patterns and motion: GTK 4 and libadwaita on Linux, WinUI 3 on Windows, SwiftUI and AppKit on the Mac. A widget of its own needs a one-line reason why the stock one does not fit. | V |
| REQ-P-02 | C | **Segno owns the state.** The live queue, who plays it, DJ queues, resume points, plays and ratings are shown from Segno and changed only through Segno. The app has no queue of its own. | T |
| REQ-P-03 | C | **Segno owns derived data.** Colours, loudness values, cover sizes, sort letters, genres and DJ picks come from Segno. With no value the app shows a plain default and never works one out. | T |
| REQ-P-04 | C | **No fallbacks.** The app needs the Segno version its contract names, says so when the two do not fit (REQ-SES-09), and has no code for older servers. | T |
| REQ-P-05 | A | **A single click never starts music, except on a ▶ or a Play control.** On a touch screen in a browser, a tap on a song plays it. | V |

## 2. Sign-in and connection

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-SES-01 | C, A | The user signs in once with server address, user name and password (§3.1). Later starts need no sign-in. The password is never stored. When Segno takes no sign-in for a while after too many wrong ones (429), the app says so. | T, S |
| REQ-SES-02 | A | The device token is kept in the desktop's password store (on Linux the Secret Service, on the Mac the Keychain). When that is locked or missing, the app says so and stores the token nowhere else. | T, V |
| REQ-SES-03 | C, A | Signing out revokes the token at Segno (`/auth/logout`) and deletes it here, also when the app could not connect before. If Segno cannot be reached, the app says that the token may still be valid there. | T |
| REQ-SES-04 | C, A | When Segno refuses the token (401 `unauthorized`), or closes the connection as signed out (1008), playback here stops and the sign-in page appears. Any other 401 is not from Segno, for example from a proxy with a sign-in of its own: it counts as no answer, and the token stays. | T, S |
| REQ-SES-05 | C, A | Every request except media, the push connection included, carries the `Segno-Device` header (§7.9.17): its platform, app, app name and version (`linux`, `segno-linux`, `Segno for Linux`; on the Mac `macos`, `segno-macos`, `Segno for Mac`), `player=1`, the computer's name and model, and `laptop` when it has a battery, else `desktop`. The install id is made once and kept. | T, S |
| REQ-SES-06 | C | The app keeps one push connection. When it drops, or is silent for 2 × `heartbeatMs`, the app reconnects after 1 s, doubling to 60 s, with jitter, and at once when the network returns or the computer wakes. | T |
| REQ-SES-07 | C, A | While push is down, the app polls as §11.3 says and shows that it is reconnecting once that takes longer than 5 s. The pages stay usable. | T, V |
| REQ-SES-08 | C, A | When Segno cannot be reached at the start, the app shows why, offers Try Again, and keeps trying by itself. This includes a Segno that answers with a server error. | T, V |
| REQ-SES-09 | C, A | The core knows the one version of Segno's contract that it is built for, and compares it with `apiVersions` of `GET /server` (§2.6): after every connection, and when Segno refuses one, unless it is only busy or not ready. The app can tell a connection that failed because of the versions from one that failed for another reason. A sign-in that fails for this reason says so too, when Segno lists its versions in `GET /health`. The app shows a message that says whether the app or Segno needs an update, and takes it away when the two fit again. It blocks nothing. | T, V |

## 3. The live queue and commands

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-CON-01 | C | The app always shows Segno's live view: queue, current song, position, state, playing device. An older answer never replaces a newer state. The playing song is marked at its own row of the list that is shown, or at none. | T |
| REQ-CON-02 | C | The position runs on between updates from Segno's `positionMsAt` and `serverTime`, so a wrong clock on this computer does not matter. While a song that is to play here still loads, it stands still where the song will begin, unless another device plays on until then. | T |
| REQ-CON-03 | C | **Controls act where the music plays.** While this computer holds the lease, Pause, Next, Previous and Seek act here at once and are then written to Segno. Otherwise they go to Segno as commands. Play always goes to Segno. | T, S |
| REQ-CON-04 | C | The app never starts music by itself: not at start, on waking, on reconnecting or on coming to the front. It plays only with a lease from Segno. | T |
| REQ-CON-05 | C | Every press has its own `commandId`. A call repeated because its answer was lost reuses it, so Segno carries the press out once. A press that is carried out anew gets a new one (§7.9.5). | T |
| REQ-CON-06 | C | A command that gets no answer ends after 10 s with a message and does not block later presses. | T |
| REQ-CON-07 | C, A | When another device could not carry out a command, the app says so in one line that names the device, on every page and in Now Playing. A command replaced by a newer one says nothing. | T, V |
| REQ-CON-08 | C, A | **Play On** lists this computer first, then the other devices that can play and are online. Offline devices are not listed. Choosing one moves the music there at the same place. The old device plays on until the new one has started. Until then the app can tell which device the music is on its way to. | T, S |
| REQ-CON-09 | C, A | When the playing device is lost, the app shows its name and where it stopped, and Play still works. | T, V |
| REQ-CON-10 | C, A | Queue edits (add, play next, insert, remove, move) go to Segno with their index guards. When the list changed meanwhile, nothing is moved or removed by mistake: the app takes the new list and makes an insert, a removal or a move once more for the songs and the place that were meant. When these cannot be found, it says that the edit did not happen. | T, S |
| REQ-CON-11 | C, A | A press that Segno refuses says why in one line. What is known to be impossible is not offered. | T, V |
| REQ-CON-12 | C | Previous starts the song again after more than 3 s or on the first song, and otherwise goes back one song, here as everywhere (§7.9.5). | T |
| REQ-CON-13 | C, A | **What is added to the queue goes to Segno in the order in which the user added it**, however long each takes to read. Songs of an album, a disc or a playlist are read at once, a few of them at a time, each for up to 10 s. When one cannot be read or has no songs, the app says so, and the next ones go on. A drop at the end stays at the end. What still waits when the user starts a new queue, plays something else, goes back to an earlier queue, signs out or closes the app, or when the computer sleeps, is not added later. When another device starts another queue, a drop between songs ends with a message, and Add to Queue and Play Next go to the queue that is live then. Pause and Next change none of this, and a removal or a move waits for an addition only when the place of that one depends on it. | T |
| REQ-CON-14 | C | **Each press gets exactly one result**: done, given up or failed. It is done when the live view shows it, and failed only together with a message that says why. A press that nobody waits for any more, because the user went on, the computer slept or the session ended, is given up without a word. | T |

## 4. Playing on this computer

These requirements protect the listening state. Each one has automated tests of its bad timings: late, lost,
repeated and overtaking answers.

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-PLY-01 | C | A song change, seek or pause is written to Segno in the order it happened, and a song change with its true cause (§7.6). While playing, a heartbeat goes out every `renewMs`. | T, S |
| REQ-PLY-02 | C | **A pause is never lost.** It ends the lease. If its write fails, it is sent again until Segno has it or grants a new lease. | T |
| REQ-PLY-03 | C | **No press overtakes a pause.** Play, Next, Seek, a picked song or a transfer right after Pause waits until Segno has the pause, for a limited time. | T |
| REQ-PLY-04 | C | **Two devices never play at once because of this app.** A start from another device is confirmed only when sound starts. If Segno does not confirm this computer as the player in time, it stops. | T, S |
| REQ-PLY-05 | C | A start that fails is reported to Segno with its reason. After Play On, the other device plays on. | T, S |
| REQ-PLY-06 | C | A `stop` from Segno ends playback at once, but only if it is meant for the lease held here. `lease_lost` does the same. | T |
| REQ-PLY-07 | C | During a short outage the music plays on, and the next write takes the old lease up again (§7.9.4). | T, S |
| REQ-PLY-08 | C | After an outage, Segno learns which song plays here. The song that plays here wins over an older place at Segno. | T |
| REQ-PLY-09 | C | The place in the song survives pause and transfer, also when an earlier write was lost. It survives quitting when Segno answers within the 2 s of quitting. | T |
| REQ-PLY-10 | C | At the end of the queue the app writes `finished` and releases the lease. When Segno goes on with a DJ, Now Playing and the colour stay until the DJ's first song plays. | T, S |
| REQ-PLY-11 | C | Editing the queue does not interrupt the song that plays, unless that song is removed. | T, S |
| REQ-PLY-12 | C | A play that Segno could not see is kept on disk and uploaded later (§9.2). A play Segno saw is not uploaded. Waiting plays belong to one server and account, survive a crash, and an unreadable file is set aside, not overwritten. | T, S |
| REQ-PLY-13 | C | A press while a song is still starting counts: the app ends in the state asked for last, never silent but shown as playing, and never playing without heartbeats. | T |
| REQ-PLY-14 | C | Previous restarts the song when it has played for more than 3 s, or is the first one; otherwise it goes to the song before. A queue that ran to its end takes neither Previous nor a seek (§7.7). Next is offered only where Segno takes it: a song follows, the queue repeats, or a DJ plays. | T |
| REQ-PLY-15 | C | Songs that are gone from the library stay in the queue's list but are skipped. When none is left to play, the app says so. | T |
| REQ-PLY-16 | C | A player that is busy with something else can refuse a start. Segno hears `cannot_play`, no message is shown here, and after Play On the other device plays on. After any other start from elsewhere the queue is paused. | T |

## 5. Sound

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-SND-01 | C | Songs stream in their original format. | T |
| REQ-SND-02 | C, A | **Gapless:** FLAC and Opus are sample-exact from one song to the next. MP3, AAC and Vorbis play to the end, gapless as well as the format allows. A song that is started begins with its first sample. On Linux, 50 ms of silence before a start from silence take the place of what PipeWire leaves out there. Known limits: between songs of different sample rates the output opens again, and about 20 ms on each side are lost. On Linux usually up to about 20 ms are lost at the end of the last song, because Ubuntu's libmpv closes the output too early. | T, H |
| REQ-SND-03 | C | ReplayGain is always on, from Segno's values and by the shared rule of §7.9.15. It applies from the first sample and never changes during a song. | T |
| REQ-SND-04 | C | A stream that breaks off early is taken up again once at the same place, without a second play being counted. If that fails, the app pauses there and says why. | T |
| REQ-SND-05 | A | Sound goes to the desktop's default output and follows when it changes. | S, H |
| REQ-SND-06 | C, A | The app's volume and mute are remembered, and apply to this computer only. While another device plays, no key or menu entry changes them. | T |
| REQ-SND-07 | C, A | A song that is damaged is skipped: the next one plays, and a notice names the one left out. A lost connection is not that. When five songs in a row fail, the music pauses and the app says why. Known limit: a file that Segno no longer has (404), or that changed since its last scan (503), is taken for a lost connection. | T, V |
| REQ-SND-08 | C | **Pause and Resume fade.** On Pause, here or from another device, the sound goes down to silence within 0.15 s; when the music goes on inside a song, it comes up as fast. Segno gets the pause and its place at the press, so Resume repeats what faded. The fade never reaches the next song and leaves the user's volume alone. No fade, but silence or sound at once: the last 0.2 s before the next song, a take-over on either side, Next and a picked song, the beginning of a song, lost headphones, sleep, quitting and failures. | T, H |
| REQ-SND-09 | A | When the sound output in use goes away while music plays or starts here, such as headphones that are pulled out or a headset that disconnects, the music pauses at once, without a fade. Not when the user changes the output, never on another device, and it does not go on by itself when the output comes back. Known limits: whoever changes the output and pulls the old one out within a second gets a pause too; a screen whose sound drops out for a moment pauses as well, and so may a remote desktop session on Windows when it starts or ends. On a Windows computer with one output for both the loudspeakers and the socket, pulling the headphones out does not pause. On Linux and Windows, a headset that sends Pause when it disconnects pauses another device that plays, because the desktop does not tell it from the Pause key of a keyboard. On Linux, a headset that turns to its call profile may pause, because the desktop does that by itself. | T, V, H |
| REQ-SND-10 | C | **Resume goes on at once.** A song that was paused is not loaded again within 10 minutes: once Segno has agreed, it goes on from memory at the place Segno has, also when another device moved it. The open song keeps neither the computer nor the sound output awake. After sleep, lost headphones, sign-out, or with another song it loads as always. | T, H |

## 6. Album colour

One component owns the album colour. The window, every control and every page read it from there.

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-COL-01 | C | **One colour per window.** A detail page shows its own album's, artist's or playlist's colour. Every other page and Now Playing show the playing album's, also when another device plays it. With neither, Segno's fallback colour applies. | T |
| REQ-COL-02 | C | The colours are Segno's palette (§6.7), unchanged: `raw` for fills, `text` for text, `onAccent` on fills, `backdrop` for the backdrop. | T |
| REQ-COL-03 | A | Every accent-coloured control in the window shows the album colour in every state (normal, hovered, pressed, selected, focused, disabled), popovers and dialogs included. No desktop accent shows through. | V |
| REQ-COL-04 | A | No code outside the component sets or mixes an album colour. An automated check fails the build when it happens. | T |
| REQ-COL-05 | C, A | Backdrop and controls fade to the new colour, and a movement between pages begins after that has begun. When a song of another album starts, the backdrop may follow the controls a moment later, first plain and then with the cover's colours; nothing waits for it. The old colour stays until the new one is known. It does not wait for the cover, which fades into the backdrop once loaded. No default colour flashes in between. | T, V |
| REQ-COL-06 | C | A colour that arrives late, for a page already left or an album no longer playing, is dropped. | T |
| REQ-COL-07 | C | Two songs of one album in a row cause no colour change. | T |
| REQ-COL-08 | A | With high contrast on, the desktop's own colours apply. The Mac app keeps its dark look instead: the album colour gives way to the system's text colour, the backdrop has no cover and no glow, and the whites of the player are stronger. With reduced motion, the colour changes without a fade. | V |
| REQ-COL-09 | L, M | The app is always dark, also when the desktop uses the light style. | V |

## 7. Browsing

How the pages look is in the design guide.

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-BRW-01 | A | Sections: Home, Artists and Albums. Further pages: Search, and one each for an album, an artist and a playlist. Home has all playlists, last on the page. The section a page belongs to is marked. | V |
| REQ-BRW-02 | A | Home shows Recently Played, New in Library, Best New, and Playlists. Unfinished albums are marked there and on every other album cover that is not in a row or the large one of a page. An empty shelf is left out. Recently Played and Best New always have two rows, New in Library one. At every width the last cover of a row ends at the right edge, under the arrows: the gaps stay, and the covers change size. The large cover grows with Recently Played. | V |
| REQ-BRW-03 | C, A | Albums sort by recently added, release, best new, recently played and title, in Segno's order. Headings: the letter for title, the year for release and best new. Recently added and recently played go by date in the user's time zone: this week from Monday, the rest of the month, earlier months of the year, then years; recently played has today and yesterday first. The choice is remembered. | T, V |
| REQ-BRW-04 | C, A | An album page shows cover, facts, stars and songs. The year of an album is that of its first release; another year of this edition is a fact. Where the facts fold, open or closed holds for all albums and artists and is remembered. Its Play button offers to resume where the album was left; the facts say on which device and when that was. It also offers Play from Start, which starts the album again also while its first song plays. ▶ on a cover resumes an unfinished album too, in every view, and shows that it does; the album's menu has both. | T, V |
| REQ-BRW-05 | A | An artist page lists the discography in sections, one for each type of release: Albums, EPs, Singles, Live, Compilations, Soundtracks, Remixes, Demos, Bootlegs, Interviews, Appears On. An album stands in one section only, and an empty one is left out. The oldest release comes first. One click turns the order round, and the choice is remembered. A setting makes it one list by year. | V |
| REQ-BRW-06 | C, A | Search shows artists, albums and songs while typing, in this order below each other, and every result of a kind can be reached. What Enter opens is marked in its place: the first artist, album or song, whichever name fits the words best, without regard to case, accents and signs. Enter never plays. | T, V |
| REQ-BRW-07 | A | Album, artist, playlist and song each have the same menu everywhere, by right click, long press and the menu key. What leads to the page that is already open is left out. | V |
| REQ-BRW-12 | C, A | The user's own playlists can be deleted from their menu, after a question. If the playlist was changed elsewhere since it was read, nothing is deleted and a message says so. The queue made from it plays on. | T, V |
| REQ-BRW-08 | A | Everything that is music can be dragged to the queue. A small picture with cover and title follows the pointer, the same for everything except the rows of a list on the Mac, and a line shows where it lands. On a touch screen in a browser the menu adds it instead. | V |
| REQ-BRW-09 | A | Going back returns to the page as it was left, with its scroll position. | V |
| REQ-BRW-10 | C, A | Changes in the library and ratings appear by themselves. Nothing flashes, jumps or loses its selection; only rows that differ are replaced. | T, V |
| REQ-BRW-11 | C, A | A cover on screen stays until the next one is ready, and each place has one picture size, so a resize loads none again. Covers are cached on disk with a size limit; a damaged one is fetched again. | T, V |
| REQ-BRW-13 | C | The core gives an app the waveform of a song. While Segno is still computing it, the app gets it as soon as it is there, without asking again. | T |

## 8. Queue, player bar and Now Playing

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-QUE-01 | A | The queue is a column at the end side, and its title is always "Queue" (on Linux a running DJ's name may take its place in the title bar). While it is open, its own buttons stand in it. Only the user shows or hides it, and the choice is remembered. In a narrow window it lies over the page. | V |
| REQ-QUE-02 | C, A | Three or more consecutive songs of one album show as an album block (§7.9.15). A block can be selected, moved and removed as a whole. | T, V |
| REQ-QUE-03 | C, A | Several songs can be selected, moved and removed together. An edit made elsewhere keeps selection, focus and scroll position. On a touch screen in a browser nothing is selected, and songs and blocks are moved one at a time. | T, V |
| REQ-QUE-04 | C, A | A DJ's queue is changed like any other: songs, albums, artists and playlists can be added, dropped, moved and removed. The DJ stays on, and Segno adds its next album. Only what REQ-QUE-07 and REQ-PLY-14 say differs while a DJ plays. | T, S, V |
| REQ-QUE-05 | C, A | Earlier queues are listed in a menu at the title of the queue column. Each shows a cover for every album in the order they play, from the one before the album it goes on in; played ones are dim, and a fade says that there are more. It opens filled, without waiting for Segno, and choosing one continues it. A new empty queue can be started, and the queue saved as a playlist, also while a DJ plays. | S, V |
| REQ-QUE-06 | A | The player bar shows song, position, transport with Shuffle and Repeat, Play On and volume on every page. Its layout does not move between states. While another device plays, that device's name stands in the volume's place. In a small window it shows song and transport. DJ, Queues and Show Queue stand in the title bar, at the same place on every page and in Now Playing; in a Linux window below 780 Queues is only in the queue's own bar. | V |
| REQ-QUE-07 | C, A | With a DJ, Dislike and Skip Album replace Shuffle and Repeat, which Segno does not take there. They are off while nothing is queued. A dislike can be undone from the message that confirms it. Both react to the press at once, and neither can be pressed again until the DJ has gone on or the press has failed. | T, V |
| REQ-QUE-08 | A | Now Playing shows the large cover, the song, the album's stars, and beside them the part of the queue that plays, with the playing song marked: the album's songs that stand together in the queue, the whole queue if it is a playlist, or under "Up Next" the single songs between two albums. It is the queue itself: its order, its songs, and a double click jumps within it. | V |
| REQ-QUE-09 | C, A | An album's rating can be set and cleared, and changes made on other devices appear at once. A failed change goes back and says so. | T, S |
| REQ-QUE-10 | C, A | Shuffle and repeat (off, all, one) are Segno's modes of the live queue, shown and set from the player bar. | T, S |
| REQ-QUE-11 | A | Now Playing opens by itself while music plays: after a minute without a click, key or scroll in the app, in the background after 15 seconds at most. Never while the window is minimized, or over an open menu or dialog. A setting turns this off. | T, V |

## 9. Desktop

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-DSK-01 | L | Media keys, the top bar's media controls and the lock screen show song, artist and cover, and control the live queue, through MPRIS. The token never appears there. | S, V |
| REQ-DSK-02 | A | A second start brings the running window to the front. | V |
| REQ-DSK-03 | L | While music plays on this computer, closing the window minimises it and the music goes on; otherwise closing quits. The setting "Keep playing when the window is closed" is on by default. | T, V |
| REQ-DSK-10 | C, A | Ctrl+Q (⌘Q on the Mac) always quits. Quitting pauses at the right place, releases the lease and closes the push connection with 4000, within 2 s even if Segno does not answer. | T, S |
| REQ-DSK-04 | A | Logging out or shutting down does the same as quitting. | S |
| REQ-DSK-05 | A | While music plays here, the computer does not suspend by itself. | V |
| REQ-DSK-06 | A | Before a suspend, music playing here is paused and written to Segno. After waking, also from a sleep nobody announced, the app reconnects and stays paused. After a frozen virtual machine that may take 30 s. | T, S |
| REQ-DSK-07 | L | Window size and the queue column are remembered. The app always opens on Home. | V |
| REQ-DSK-08 | L | The window works from 400 px wide to full screen, and at 100, 125 and 200 % scaling. | V |
| REQ-DSK-09 | L | Every action is reachable by keyboard, and controls have names that say their state for a screen reader. Shortcuts are listed in the app and follow GNOME's. | V |
| REQ-DSK-11 | W | Media keys and the system's media card show song, artist and cover, and control the live queue. The token never appears there. | S, V |
| REQ-DSK-12 | W | While music plays on this computer, closing the window minimises it and the music goes on; otherwise closing quits. The setting "Keep playing when the window is closed" is on by default. | T, V |
| REQ-DSK-13 | W | Window place and size, the queue column and its width are remembered. The window works at 100, 125, 150 and 200 % scaling. | V |
| REQ-DSK-14 | W | Every action is reachable by keyboard, and controls have names that say their state for a screen reader. Shortcuts follow Windows. | V |
| REQ-MOV-01 | L | A movement leads the eye and never holds anyone up: the new page is there and usable at once, and any movement can be interrupted. A cover that both sides show travels from where it was pressed to the album page or into Now Playing, and back. Other pages fade. A new song's words, cover and colour fade in. Queue rows make room, and covers glide when the queue column comes or goes. Scrolling, seeking, volume, sorting, search results and resizing the window have no movement. With reduced motion everything changes at once. | V |
| REQ-MOV-02 | L | A page opened from a tile or row shows what is known already: cover, title and colour, without waiting. A cover that is still missing leaves its place empty for 250 ms, then shows a plate, and fades in when it comes. | V |

## 10. Security, speed and quality

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-SEC-01 | C | The token goes only to the signed-in server, in a header. Redirects and links inside a stream never carry it elsewhere. | T |
| REQ-SEC-02 | C, A | No token or password appears in a log, message, crash report, command line, repository or package. | T |
| REQ-SEC-03 | C | With https, certificates are checked for requests, push and streams alike. | T |
| REQ-SPD-01 | L | On the build machine, Home shows its covers within 2 s of a start with a filled cache. | S |
| REQ-SPD-02 | A | Scrolling and resizing Albums with the full library stays smooth: no pause over 50 ms. | S |
| REQ-SPD-03 | C, A | Network, disk and image decoding never block the window. | T, V |
| REQ-QLT-01 | C | The logic of sections 3, 4 and 6 is tested without window, sound or network, on a simulated clock. | T |
| REQ-QLT-02 | C, A | A log records connection, lease, command and playback events with their ids, so a problem can be followed afterwards. | V |
| REQ-QLT-03 | C, A | An unexpected error is logged with its place and does not end the app silently. | T |
| REQ-QLT-04 | C, A | A fresh clone builds, tests and packages with the documented commands. | T |
| REQ-QLT-05 | A | A development build has its own name, settings, sign-in and running instance, so it never touches the installed app. It signs in only to test servers: this computer, and the hosts in `SEGNO_APP_TEST_SERVERS`. | T, V |
| REQ-QLT-06 | L | A script installs and updates the app in the home folder without root, once the system packages it names (libmpv, GTK, libadwaita) are installed, with its entry and icon in the app grid, and removes it again. Settings and sign-in survive an update. | V |
| REQ-QLT-07 | W | An installer puts the app into the user's own programs without administrator rights, with everything it needs, updates it and removes it again. Settings and sign-in survive an update. | V |

## 11. The core as a library

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-LIB-01 | C | `segno-client` builds and passes its tests without GTK, WinUI or any desktop service. An automated check fails the build when such a dependency appears. | T |
| REQ-LIB-02 | C | Only plain data crosses its border: commands in, states and events out. No type of a UI toolkit, the network library or the player appears there. | T |
| REQ-LIB-03 | C | The player, the password store, the clock and the network are given to the core from outside, so each app brings its own and each test can replace them. | T |
| REQ-LIB-04 | C | Calling the core never blocks. An app may call it from its UI thread. | T |
| REQ-LIB-05 | C | The core runs on Linux and Windows, x86_64 and ARM64, and on macOS, ARM64. | T |

## 12. Segno for Mac

| Id | For | Requirement | Check |
|---|---|---|---|
| REQ-MAC-01 | M | **It is arranged as a Mac app.** Where a row for **A** says something else, this one applies. The sections are a switch in the toolbar, and the section the user came from stays marked. The player is a capsule of one width that floats over the page. The queue column has no title; Queues is a button in the toolbar with a popover. The column does not lie over the page: the window becomes that much wider if it has to. Selection and default buttons have a fixed grey, not the album colour. The switches for rating badges, for grouping a discography and for opening Now Playing by itself are in the View menu. The rest of the differences are in the design guide, section 10. | V, H |
| REQ-MAC-02 | M | **The installed app and a development build never touch each other.** Each has its own name, bundle id, executable name, drag types, settings, caches, log, Keychain entry and install id, and both can run at the same time. A silent run takes no media keys and shows nothing in Control Center. | T, V |
| REQ-MAC-04 | M | It has the sign-in of REQ-SES-01. No server address and no token is in the app or in the repository. | T, V |
| REQ-MAC-05 | M | Media keys, Control Center and the lock screen show song, artist and cover, and control the live queue. A headphone button acts on this Mac: while another device plays, its Play brings the music here and its Pause does nothing. The token never appears there. | T, S, V |
| REQ-MAC-06 | M | Closing the window leaves the app and the music running, as macOS apps do. The Dock icon brings the window back. | V |
| REQ-MAC-07 | M | Shuffle and Repeat are in the Playback menu too, because macOS has every command in the menu bar. | T, S |
| REQ-MAC-08 | M | About shows version, server, connection, the player engine and the loudness value of the playing song, and copies them as diagnostics without address, name or token. | T, V |
| REQ-MAC-10 | M | A script builds a signed app with everything it needs (core, libmpv), and a check proves that it uses no library from the build machine. | T |
| REQ-MAC-11 | M | Every action is reachable by keyboard, and controls have names that say their state for a screen reader. Shortcuts follow macOS and stand beside their commands in the menu bar. | V |
| REQ-MAC-12 | M | When macOS keeps the app from the local network at the sign-in, the page says what to allow, the sign-in goes on by itself after that, and it can be cancelled. | T, V |

## 13. Not in the first version

Offline downloads and playing without Segno, choosing an output device in the app, a mini player, a tray icon, automatic
updates, Flatpak and Flathub, a KDE version, a light style, lyrics, and creating or editing playlists beyond
saving the queue and deleting one.
