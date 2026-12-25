# Segno desktop: design guide

How the apps look and speak on every platform. The apps show the same views by the same rules; toolbars, buttons, menus and window parts are
each system's own (REQ-P-01).
A difference between the apps in look or words that is not in this guide is a fault in the app or in the guide.

What the apps do is in [requirements.md](requirements.md) and is only linked here. Sizes are in logical pixels.

## Native first

This rule comes before all others here (REQ-P-01).

- **Use the system's component whenever one exists**, instead of inventing one: lists, menus, sliders, switches, split buttons, popovers, dialogs, side columns, empty pages.
- A component of the app's own needs a one-line reason, written next to it in the code and listed at the end of section 10.
- When a wish can only be met by replacing a system component with an own one, say so and stop. Don't build it before the maintainer has decided.
- Let the system draw selection, focus, insertion lines, menu highlights and scroll bars.
- What the system's component cannot do, the app does without. Example: the queue column on Linux has a fixed width, because GNOME's side column (`AdwOverlaySplitView`) cannot be dragged.

## 1. Which document says what

If two disagree, the higher row wins.

| Document | Holds |
|---|---|
| [requirements.md](requirements.md) | What the apps do, as testable requirements |
| **this guide** | The look and words all apps share, and where they differ and why |
| the app's own code | Layout and measures of its views, as far as they are not in this guide |

## 2. Colour

- The window has one album colour. Which one, and that no other accent shows: REQ-COL-01 to 07.
- It has these jobs, and nothing else uses it:

| Job | Value (REQ-COL-02) |
|---|---|
| Controls and fills: ▶ and Play, seek bar, stars, switches (Play on the pages of Linux and Mac: section 10) | `raw`, with `onAccent` on it |
| The name and the glyph of what plays | `text` |
| Links and choices that are on: artist link, chosen device | `text` |
| Signposts in a list: years of a discography, headings of the Albums page | `text` |
| The DJ that is on, in the DJ menu: its sign and its name | `text`, the sign on Windows `raw` |
| Backdrop | `backdrop` |

- Shuffle and Repeat never have the album colour, also while they are on (section 11).
- In the Queues and DJ menus only what plays has it. The other signs, the checks and the commands are white or grey.
- The name of an album, artist, song, playlist or queue in a list is coloured only when it plays. Section 5 says where.
- The ground of the player bar is black or nearly black, never the album colour. The backdrop gets dark toward it, so that the bar does not stand out.
- Everything coloured on a page has that page's colour. The playing album never brings its own: on a blue artist page its title is blue. So two accents never meet.

## 3. Ink

White on a dark ground, in four steps. An app uses its toolkit's own style for a step where one exists.

| Step | White | For |
|---|---|---|
| Primary | 92–100 % | names, titles, values |
| Secondary | about 60 % | artist, second line, the glyph of another device |
| Tertiary | about 42 % | song numbers, lengths, labels of facts |
| Off | about 28–38 % | what cannot be used now |

With high contrast the desktop's colours apply; what the Mac does is in REQ-COL-08.

## 4. Covers

There are two sets of marks. The side of the cover decides which one it has.

| | Small set: covers 64 to 119 | Large set: covers from 120 |
|---|---|---|
| Distance from both edges, every mark and ▶ | 5 | 7 |
| Rating, top right | box 16, corner 4.5, number 10 | box 20, corner 5.6, number 12 |
| Playing, bottom left | disc 16 | disc 20 |
| Unfinished, bottom left | disc 16, ring 12 across, line 2.5 | disc 20, ring 14 across, line 2.5 |
| ▶ on hover, bottom left | disc 28, sign 11 high | disc 36, sign 14 high |

**Colours, the same in both sets**

- Ground: black 78 %. ▶: black 58 %, and 72 % when the pointer is on ▶ itself.
- Edge of every mark and of ▶: white 14 %, one device pixel at 1x, half a logical pixel at 2x, drawn inside the shape.
- Number, signs and the heard part of the ring: white 94 %. The rest of the ring: white 20 %.
- No album colour. In high contrast the system's colours replace all of these (REQ-COL-08).

**Signs.** They are measured by what is drawn, not by font size or icon box, because each icon set has other margins. Width × height, centred in the disc:

| Sign | Disc 16 | Disc 20 |
|---|---|---|
| Speaker with waves | 10 × 8.5 | 12 × 10 |
| Speaker without waves | the same speaker as above, so the same height; centred by itself | same |
| Phone | 7 × 9.5 | 8 × 12 |
| Laptop | 11 × 8 | 13 × 10 |
| Any other device | fits into 11 × 9.5 | fits into 13 × 12 |

Half a pixel more or less is fine if the sign is sharper for it. Where the system's speaker has other proportions, its width counts and the height follows: 10 × 7.5 and 12 × 9 with SF Symbols. Which sign stands when: section 5. The number of the rating is semibold.

**Which mark**

- Bottom left there is one at a time: ▶ before playing, playing before unfinished. The rating always stays.
- The rating shows only on rated albums. Best New on Home shows none, because every album there has 4 or 5. The Best New order in Albums shows them, as every order there does.
- The ring starts at the top and runs clockwise. It shows from 10 %, on every album cover from 64 up, in every view (REQ-BRW-02), but not on the large cover of the album's page and of Now Playing. A screen reader says it with the album's name: "Unfinished, 40 %".
- ▶ comes when the pointer has rested on the cover for 150 ms: it fades in over 120 ms, and the mark below goes at the same moment. When the pointer leaves, ▶ goes and the mark is back.
- **▶ has a ring exactly when it resumes,** and it resumes every unfinished album, in every view (REQ-BRW-04). It is the ring of the unfinished mark, only larger, and means the same, but it has no limit of 10 % and also stands in rows.

| | Covers 64 to 119 | Covers from 120 | Rows, cover under 64 |
|---|---|---|---|
| Ring round ▶, across | 24 | 30 | round the bare sign: 24 on a cover of 40, 30 on one of 52 |
| Its line | 2 | 2.5 | 2 and 2.5 |

  - The heard part is white 94 %, the rest white 30 %. It is drawn from 5 % to 95 %, so it is never empty nor closed. It comes and goes with ▶, does not move, and stays the same when the pointer is on ▶ itself. In high contrast the rest has a line of 1.
  - The album in the live queue has no ring: paused, ▶ goes on with it; while it plays, ▶ does nothing.
- **The album's name on Home.** Covers without words have their name beside the heading of their shelf, in one line that ends in dots, and its room is always kept. The line follows the pointer once nothing has changed for 150 ms. It fades in and out over 120 ms, and changes without a fade from one cover to the next. So it comes together with ▶, and does not blink in the gaps between covers. With reduced motion it waits as long and does not fade. On Linux and Windows keyboard focus shows it at once. While the line is there, these covers have no tooltip with the name; a screen reader says it on the cover. With only one album in Recently Played there is no shelf and no line beside the large cover, so its tooltip names it then.
- **While music is dragged,** the same small picture follows the pointer for everything: covers of every size, artists, playlists, headings and songs (rows of a list on the Mac: section 10). It is the cover at 28 and the title in one line, bold, about 32 characters at most, on the ground of a menu (on the Mac 90 % opaque). Several songs show the first one's cover and their number: "3 songs". It hangs 14 to the right of the pointer and 16 below it, so the line that shows where the music lands stays in sight, at least to the left of the pointer. What is dragged stays as it is at its place. Where nothing can land there is no line, and a drop there changes nothing. A drop on the empty queue only adds: nothing starts, and a DJ stays on.
- The triangle of ▶ stands about 7 % of its height to the right of the middle, because it looks off centre otherwise.

**While a cover grows.** The marks keep their size and their distance from the corner. At 120 the whole set changes at once, together with the corners, without an animation. Covers of one row have the same side, so they change together. In a normal window no row on Home or in Albums crosses 120; in a narrow Linux window New in Library and Albums can, because their covers are smaller there.

**Corners of the cover.** Under 48: 4. From 48 to 119: 6. From 120: 8, also for Home's large cover. Only the large cover of a page and of Now Playing follows the system (section 10). Artists are round, except on their own page. **Edge:** white 14 %, as wide as the edge of the marks. A transparent picture, such as a playlist's collage made by Segno (`generated`), has no edge, no ground and no cut corners, also while it moves to a page and back.

**One part for covers in each app.** It has three layers, and no page puts them together itself:

- the picture: loading, corners by its size, edge, and the sign for a missing one
- the cover with marks: rating, playing, unfinished, ▶ with its ring. It alone decides which of them show
- the tile or the row: words, click, menu and drag

Places with something of their own (a backdrop, a cover on its way between pages, the earlier queues) use the picture alone.

**Covers without marks.** Under 64, and the large cover of a page and of Now Playing. In a row the playing sign stands before the title or in place of the number. In rows outside the queue and Now Playing's list, a click on the cover plays: the cover darkens by black 45 % under the pointer, and ▶ stands in its middle without a disc, 28 % of the side high, at least 11.

**Size and picture**

- **Resizing:** covers change size and gaps stay the same, on Home and in Albums. When there is room, one more cover appears and all get a little smaller. The last cover of a row ends at the right edge (REQ-BRW-02); a few leftover pixels may go into the gaps.
- **Large cover of a page:** it grows with the window, up to 400.
- **Pictures:** each place always loads the same one of Segno's sizes, whatever the window or the screen's scale, so no cover gets sharper while resizing (Windows: section 10):

| Picture | Places |
|---|---|
| 192 | the queue and the earlier queues, the player bar, songs and artists in rows, the artists and albums after the first 20 that Show All adds in Search on Linux and the Mac, the backdrop |
| 472 | every cover that opens an album or a playlist: on Home, in Albums and Search and on an artist's page; also the larger circles of artists and the first 20 artists in Search, because their page opens with that picture, and the four covers of a playlist without a picture |
| 960 | the large cover of an album, artist or playlist page |
| 1440 | Now Playing |

- **No blurred cover first:** a page shows at once the largest picture of its cover that is in memory, until its own is there. That is why a cover that opens an album has at least 472. A list of artists has thousands of pictures and would scroll less smoothly with it, so its rows keep 192. Search on Linux and the Mac keeps every artist and album found after Show All, so those after the first 20 have 192 too: 1,000 of 472 would take 850 MB on Linux and over 500 MB on the Mac. When the pointer rests on a cover that opens an album or a playlist for 80 ms, the page's own picture is read ahead.

## 5. The playing mark

1. In a list, the title of the playing song, album, playlist or queue is in the page's album colour. Names under covers and names of artists stay white; there the glyph is enough.
2. One glyph says where the sound is.
3. The glyph is on the cover, instead of the song number, or before the name: the first of these that the view has.

| State | Glyph | Its colour beside text | A screen reader adds |
|---|---|---|---|
| Plays here | speaker with waves | album colour, `text` | "Playing" |
| Paused here | speaker without waves | album colour, `text` | "Paused" |
| Plays on another device | that device's glyph | secondary ink | "Playing on Pixel 9" |
| Paused on another device | that device's glyph | secondary ink | "Paused on Pixel 9" |
| That device is offline | that device's glyph | secondary ink | "Paused, Pixel 9 is offline" |

The speaker always means this computer. A coloured title is coloured in all five states. Its weight does not change, except in Now Playing's list, where it is medium.

| View | Where the glyph is |
|---|---|
| Home, Albums, discography | on the cover |
| Album page, songs in an album block of the queue | instead of the song number |
| Playlist page, search, artists, playlists, single songs in the queue, Queues menu | before the name |
| Now Playing's list | as in the queue |

- The playing thing is the current song, its album, its artist, and the playlist the live queue came from.
- A row has one glyph and no background of its own. A background means hover or selection. A selected row keeps its mark.
- The player bar's song has no mark. The Play On button says where the music plays: on this computer only its glyph, without a name or a background; on another device that device's glyph and name, on a tinted background, in the place of the volume too (section 7). Its tooltip names the device in both cases. Nothing else in the bar repeats it, and on Linux nothing else in the bar has a name on a tinted background.
- In Play On and the DJ menu a check marks the choice. In the DJ menu it is in primary ink.
- Play On lists this computer first, then only the devices that can play and are online now, in every client (REQ-CON-08).
- One function in each app turns state and device into glyph, colour and words. No view decides for itself.

| | Linux | Windows (Segoe Fluent Icons) | Mac (SF Symbols) |
|---|---|---|---|
| Plays here | `audio-volume-high-symbolic` | E995 | `speaker.wave.2.fill` |
| Paused here | `segno-speaker-quiet-symbolic` | E992 | `speaker.fill` |
| Phone | `phone-symbolic` | E8EA | `smartphone` |
| Tablet | `tablet-symbolic` | E70A | `ipad.landscape` |
| Laptop | `segno-laptop-symbolic` | E7F8 | `laptopcomputer` |
| Desktop | `computer-symbolic` | E7F4 | `desktopcomputer` |
| Car | `segno-car-symbolic` | E804 | `car` |
| Web | `segno-web-symbolic` | E774 | `globe` |
| Other | `segno-speaker-symbolic` | E7F5 | `hifispeaker` |

Names with `segno-` are the app's own icons, where Adwaita has none that fits.

## 6. Lists

- **Song row:** number or cover, title, second line only when it says something new (another artist, the album), length at the end. The song an unfinished album was left at says "0:40 of 2:38" there, and so does the song at which the live queue is paused, on the pages of albums and playlists and in Search. In the queue and in Now Playing's list the length stands alone, because the seek bar beside them shows the place. While a song plays, its length stands alone everywhere. No lines between rows.
- **Discography row:** year, cover 64, title, length and kind.
- **Discography sections:** every kind of release has its own, and one without releases is left out. An album stands in one section only: the first that fits.

| Section | Segno's `appearsOn` or `releaseTypes` |
|---|---|
| Appears On | `appearsOn` |
| Live | `live`, `concert recording` |
| Compilations | `compilation`, `anthology` |
| Soundtracks | `soundtrack` |
| Remixes | `remix`, `dj mix` |
| Demos | `demo` |
| Bootlegs | `bootleg` |
| Interviews | `interview` |
| EPs | `ep` |
| Singles | `single` |
| Albums | everything else |

This table is the order of the question, not of the page; section 8 has the order of the page.
- **Shelves on Home:** Recently Played, New in Library, Best New, and Playlists at the bottom. No shelf on Home has a link to everything; the arrows lead through a shelf, and Playlists holds all of them.
- **Recently Played on Home** leaves out the album that is playing, or paused in the live queue, and so does the large cover beside it: the player shows it. The other shelves show it, with its mark. Recently Played on Artists keeps the playing artist, marked.
- **Playlist in a list:** its second line is "9 songs · 47m". An empty one says "0 songs".
- **Second lines** join facts with " · ". A fact that is not known is left out, with its separator. A missing song number is "–".
- **Search** is one page in all three apps: Artists, Albums and Songs, in this order below each other, without a title of its own. A kind with no results is left out.
  - Artists look like albums there: a tile with a picture of 52, round for artists, and beside it the name and a second line, "2 albums" or "Babymetal · 2019". They stand in up to three columns, in fewer when the page is narrow, and each of the two kinds has two rows. Songs are the first 20, as rows of the app's own height. A heading says how many there are, and has Show All while the page shows fewer.
  - What Enter opens stands in a soft box, in its own place in the list, with the sign of the Return key at the box's end. It is the first artist, the first album or the first song, the one whose name fits best: equal to the words, then begins with them, then has a word that begins with them, then any other. When two fit as well, the artist goes before the album and the album before the song. Case, accents and signs do not count. The core chooses it with each answer (`Found`), so the apps cannot differ. A song opens its album. Nothing plays.
  - The box is the plate the app shows under the pointer, always there, and white 10 % under the pointer in all three apps. It is no selection and does not follow the keyboard's focus. A screen reader says "opens with Return" after the name, on Windows "opens with Enter", as the key is called there. With larger text a tile grows.

| Search | Linux | Windows | Mac |
|---|---|---|---|
| Tile | 64 high | 64 high, 12 inside, so that all covers of the page stand in one line | 60 high |
| Between columns, between rows | 24, 4 | 16, 4 | 24, 4 |
| Between the kinds | 16 | 20 | 32 |
| Song, its cover | 48, 36 | 48, 40 | 40, 30 |
| Box | white 7 %, corners of 8, 6 wider than the tile on both sides | `SubtleFillColorSecondaryBrush`, as wide as the tile, its corners | white 6 %, corners of 8, 6 wider than the tile on both sides |
| Return sign | `AdwShortcutLabel` | glyph E751, 14, secondary ink, 12 from the box's end | `return`, 13, secondary ink, 12 from the box's end |
| Show All | the list grows on the page | goes to the kind's tab | opens a page with that kind only |
| Empty field | the page "Search", because the field belongs to it | back to the page before | back to the page before |

- A click selects, a double click or Enter plays, ▶ plays at once (REQ-P-05). This holds for every list of songs, also in Now Playing. In Search on the Mac there is no selection, and a click does nothing. Space plays and pauses in these lists too, on Windows and the Mac; on Windows Ctrl+Space adds the focused song to the selection or takes it out. On Linux Ctrl+Space plays and pauses, as everywhere there.
- **Now Playing's list** has one height for songs, whatever the album's length: 36 on the Mac, 34 on Windows, 40 on Linux; with a cover 48, 44 and 52. On Linux a song by another artist has a second line and is 48 high. A song's row is never lower than 1.7 times the line height of its title, and with a cover never lower than the cover and 12. Rows are not squeezed to avoid scrolling. A list that fits starts under the header's line and neither scrolls nor fades; a longer one scrolls, fades at its ends (not on Windows), and shows the playing song about a third down when Now Playing opens and when another album, playlist or group of single songs begins. At every other new song it goes along only if the song before was in sight and the new one is not fully in sight, then again to a third down. Whoever has scrolled away is left alone, and a song that is in sight already does not move the list, also after a double click. With larger text the rows grow.
- **Disc headings** in the queue and in Now Playing's list stand there when the album has several discs and the songs of each disc stand together. If a disc would get a second heading, as with Shuffle, all of the album's disc headings are left out.
- Everything that is one kind of music has the same menu wherever it stands (REQ-BRW-07). Two things are left out, because they would do nothing or nothing new:
  - What leads to the page that is already open: Show Album in the menu of a song on its own album's page, Show Artist in the menu of an album on its own artist's page. In Now Playing and in the queue both stay.
  - Show Album in the menu of an album, Show Artist in that of an artist, and the like in that of a playlist: a click on it does that (Mac: section 10). An album's heading in the queue has it, because a click there selects.
- **Queues menu:** the name, and under it the time it was played last, with the glyph of the device that played it before it, 6 apart, in secondary ink (12 on Windows); no number of songs. While a queue plays, the time is "now". When the playing mark in the row already shows that device, the glyph is left out: the speaker stands for this computer. An unknown device has no glyph and leaves no gap. The device's name is the line's tooltip, and a screen reader says "Snuggles, 17 minutes ago, Work laptop".
  - Under the current cover stands how far its album got: on Windows a bar of white 82 % on a track of white 16 %, 30 × 2, where the track also shows at the very start. An album of one song has neither.
  - The only line stands above the commands: New Queue, then Save as Playlist…, with their keys in secondary ink. Saving is off only while nothing is queued; what a DJ has queued can be saved too.
- **While a DJ plays** nothing else looks or works differently: the queue, its menus, dragging, saving and the menu beside Play are the same as without one. Only Dislike and Skip Album stand in the places of Shuffle and Repeat, and the DJ's button has its name. So nothing has to say what a DJ's queue does not take.
- **DJ menu:** no lines. Only the DJ that is on has the album colour, on sign and name. The other signs are grey: on Windows white 75 % on a plate of white 6 %, 32 with corners of 4; on Linux dimmed and without a plate. Second lines are in secondary ink. Names are regular on Windows, also the one that is on; Linux keeps GNOME's bold for that one. Skip Album is not in the menu: it is a button in the player and has its keys, which its tooltip names.
- **Queue:** album blocks and single songs (REQ-QUE-02). Played and coming songs look the same; the mark says where the queue is.
  - The line under an album's name is "Devin Townsend · 2021 · 39m". When it does not fit, the year goes first, with its separator; then the end of the artist's name is cut with dots. The length always stays whole.

## 7. States

- **Waiting:** what is known shows at once. Nothing flashes (REQ-BRW-10, REQ-BRW-11).
- **Empty:** a glyph, a short heading, one sentence that says what would fill the page. An empty shelf is left out (REQ-BRW-02). The search with no result is such a page, and its words stand there once.
- **Empty playlist:** the head stays as on every playlist, its line says "0 songs", and Play, its menu and Shuffle are off. In the place of the songs stands "This playlist has no songs yet." in secondary ink. The app cannot add songs to a playlist, so it promises nothing.
- **DJ, Queues and Show Queue** stand in the title bar in this order, on every page and in Now Playing, always as far from the window's right edge. What grows or appears (a DJ's name, Play On, volume, close) stands to their left, and further left the main menu, or Settings on Windows. So the three stand over the queue column when it is open. Their menus open downwards.
  - The DJ button is only its sign; while a DJ is on, its name stands beside it. Both have the ink of the buttons beside them, with or without a DJ: no album colour, no plate, no dot. A plate is there only under the pointer and while the menu is open, as on the others.
  - A long name ends in dots, and the tooltip has all of it. Where there is no room for the name, or it is not known yet, the sign stands alone and nothing else marks it.
  - Show Queue in Now Playing closes it and opens the queue, also when the queue was already set to open.

| The DJ's name | Linux | Windows | Mac |
|---|---|---|---|
| Longest | 12 characters | 100 | 150 |
| Only the sign | in a window below 900; the open queue's bar shows the name at every width | never | Now Playing below 900 |

- **Search box on Windows.** It is always in the title bar, also in Now Playing: 240 × 32, in the middle of the window. When the right side needs the room it leaves the middle, and only then it gets shorter, down to 100. At least 24 stay free on each side of it, to drag the window.
  - Ctrl+F puts the keyboard in it and selects its text. In Now Playing the first letter closes Now Playing and shows the results.
  - Without words in it the results page goes away, and the page before it is back, as with Back. When the words are deleted by hand the keyboard stays in the box. Esc empties it and gives the keyboard back to the page; a second Esc in Now Playing closes that. A click on the page takes the keyboard out of the box too, so Space plays and pauses again.
  - On the results page it shows the words searched for, also after Back. Elsewhere it is empty.
- **Length of the seek bar** in the player bar: at most 480 on Linux and Windows. In a wider window the transport and the seek bar stand in the middle, and the song gets up to 480. On Linux the song takes its 480 in one step, in a window from 1800 on; from 1280 to there it stays at 270, and the transport may stand up to about 50 right of the middle. The volume stays at the right edge; on Windows its bar is 100 long, in a window below 1200 64. The Mac's capsule has one width.
- **Another device plays:** its button takes the place of Play On and the volume, because the volume is this computer's only (REQ-QUE-06). It is the button of section 5, with the same menu, tooltip and offline look; only its width is new, and its contents are centred. Everything else in the player bar stays in its place.
  - On Windows, Play On in Now Playing's title bar is as white as the buttons beside it, sign and name, also on another device's plate. In the player bar it keeps the bar's ink. Offline it is quiet in both.
  - It changes at once, without a movement, when the music has arrived there. While the music moves, in either direction, Play On and the volume stay as they were and are not dimmed. When the music comes back, so does the volume, at this computer's level.
  - A name that does not fit ends in dots; the tooltip and a screen reader have all of it. Keyboard focus on the volume goes to the button.
  - The keys for louder, quieter and mute do nothing then, and their menu entries are off.

| The device's button | Linux | Windows | Mac |
|---|---|---|---|
| Player bar | 168 × 34; in a window from 780 to 1099 wide 72 × 34, only the glyph; below 780 none, as while it plays here | 183 × 32, in a window below 1200 147 × 32, and no line before it | the pill, in the place of the speaker |
| Now Playing | as wide as its name, at least 74; in a window below 780 74, only the glyph | as wide as its name (at most 100 for the text), at least 68; in a window below 1200 only the glyph and its dot | the pill, as in the capsule |

- **Lost device:** the player bar says "Pixel 9 is offline · stopped at 1:41" in place of the artist (REQ-CON-09).
- **When the versions of the app and the server don't fit** (REQ-SES-09), the app says so, in one place at a time, with the words of section 8:
  - While the library is there, it is one line at the top of the page, below the title bar. Everything stays usable, and the page moves down by the line's height instead of being covered. Linux has an `AdwBanner` without a button, Windows an `InfoBar` of severity Warning, the Mac a strip below the toolbar with `exclamationmark.triangle`, under which the page scrolls as under the toolbar. Now Playing may cover it.
  - When the app cannot connect because of it, the message takes the place of the reason on the page Can't Connect to Server. The title, the address and the buttons stay. A server that only does not answer is still "not answering".
  - When the sign-in fails because of it, the message stands where that page's other messages stand, and no field is marked as wrong. When the sign-in works all the same, the line at the top of the page says it.
  - It cannot be closed. It goes by itself as soon as the versions fit. A screen reader says it once, when it appears.
  - While the connection is lost, the line on Linux and Windows says that instead, and the message comes back after it. On the Mac the player bar says it, so the strip stays.
- **A failed command** is one sentence in the system's own short message. It says what did not happen, without codes.
- **Now Playing** closes with a click on the cover, with Esc, with Back, which leaves the page behind it as it is, and with the arrow or button of its title bar. Esc first closes an open menu or clears a selection. No hint lies on the cover; its tooltip says it (section 8).
- **The queue over the page,** as in a narrow window or on a phone, is closed first by Back and by Esc; only the next press leaves the page. Esc first closes an open menu or clears a selection. Beside the page the queue stays open, and Back is only for the page.
- **Now Playing's size.** The page under the title bar alone decides it, so nothing moves from song to song. Cover, words and buttons are one block, with the list beside it from the cover's top to the end of the buttons, and all of it stands in the middle. Without the list, the album's name and stars stand beside the artist on Linux, in a browser and on the Mac.

| Now Playing | Linux and browsers | Mac and Windows |
|---|---|---|
| Cover | as large as width and height allow, 80 to 600 | the same, whole pixels, 220 to 600 beside the list, 180 to 480 without it |
| The list shows | on a page from 900 wide | when the cover beside it is at least 360 wide by the page's width (a page from 824) and 220 by its height |
| Width of the list | 420 | what is left, 320 to 440 |
| Between cover and list | 64 | 64 |
| Least margins | sides 40, top 20, bottom 40; without the list sides 24, top and bottom 20 | 40 on all sides |
| Words and buttons under the cover | as wide as the cover, but at least 340 where there is room, with a smaller cover in their middle | as wide as the cover |

- **Controls** say their state to a screen reader, not only by colour (REQ-DSK-09, REQ-DSK-14).

## 8. Words

Plain, short English. The same thing has the same name everywhere. Capitals follow the system (section 10); the table shows title case.

| For | Words |
|---|---|
| Sign-in page: title, line below, fields, button | Welcome to Segno · "Sign in to your Segno server." · Server Address, User Name, Password · Sign In |
| Its messages | "This is not a server address. Example: https://music.example:7440" · "There is no Segno server at this address." · "No Segno server answers at this address." · "The user name or password is wrong." · "Too many attempts. Try again in a few minutes." After Segno has signed the device out: "This computer was signed out at Segno. Sign in again.", with "This PC" on Windows and "This Mac" on the Mac. Only what the system itself asks for or refuses, such as its password store or the local network, has words of its own |
| Segno cannot be reached at the start (REQ-SES-08) | Title: Can't Connect to Server. Below it the server's address without "https://", and on the next line "Segno is not answering. The app keeps trying by itself." or "Segno answers with an error. The app keeps trying by itself." Button: Try Again |
| The connection is lost later (REQ-SES-07) | "The connection to Segno was lost. The app keeps trying." as the line at the top of the page on Linux and Windows, and as a tooltip · "Reconnecting…" where there is room for one word, as in the Mac's player bar |
| The versions of the app and the server don't fit | App too old: "This app is too old for your Segno server. Update this app." · Server too old: "Your Segno server is too old for this app. Update Segno on your server." The same words in every place |
| Play button | Play · Pause · Resume (the paused live queue) · Resume Song 4 (an unfinished album) |
| Its menu | Play from Start |
| Beside it, on the pages of albums, artists and playlists | Shuffle |
| Flat "…" button after Shuffle, on the page of the user's own playlist, tooltip | More Options |
| ▶ on a cover, and its tooltip | Play · Resume (the paused live queue) · Resume Song 4 (an unfinished album) |
| First entry of the menu of an album or a playlist | Play · Resume (the paused live queue) · Resume Song 4 (an unfinished album; a playlist has no such place), but Pause while it plays, and then it pauses. Play from Start comes next whenever the first entry is not Play. An album that is in the queue but not the current song's counts as not in the queue. A playlist is the current one when the live queue was started from it |
| Any music's menu | Play · Shuffle · Play Next · Add to Queue · Rating · Show Album · Show Artist |
| Artist's menu, in addition | Play Newest · Play Best Rated |
| Playlist's menu, last, after a line | Delete Playlist… |
| Tooltip of the large cover in Now Playing | Close Now Playing (Esc) |
| Queue | Nothing Queued · New Queue · Save as Playlist… · Remove from Queue |
| Head of the Queues menu | Queues, without a second line. Linux has no head |
| Head of the DJ menu | DJ · "Let Segno's DJ pick your music, one album at a time." |
| DJ button, tooltip and screen reader | DJ, and the DJ's name while one plays: "DJ: Liked" |
| Album sorts | Recently Added · Recent Releases · Best New · Recently Played · Title |
| Artist sections, in this order | Albums · EPs · Singles · Live · Compilations · Soundtracks · Remixes · Demos · Bootlegs · Interviews · Appears On; as one list: Releases |
| Link to all search results of a kind | Show All |
| Disc | Disc 2 · Live |
| Line under an album's title, in this order | EP (the kind, if it is not a plain album) · 1987 · CD · Deluxe Edition · 10 songs · 38m |
| Album facts, in this order | Stopped (an unfinished album) · Genres · Edition · Added · Label · Catalogue · Format · Plays |
| Where it plays | Play On · Playing · Paused · Playing on Pixel 9 |

- **Deleting a playlist** asks first in every app, because Segno cannot bring it back. Only the user's own playlists have the entry (not `readOnly`), wherever their menu is. On their page a flat "…" button after Shuffle opens the same menu. The menu beside Play does not have the entry: it holds ways to play, and it is off for an empty playlist. No app colours the entry itself; the Mac gives it the system's destructive role. The question: "Delete “Road Trip”?", under it "The playlist disappears on all your devices. Its songs stay in the library.", with Cancel and Delete. On Linux and Windows Cancel is the default; on Linux Delete has the destructive style. On the Mac Return deletes and the button is not red, because the action was chosen on purpose ([Apple HIG, alerts](https://developer.apple.com/design/human-interface-guidelines/alerts)). Its page then goes back to the one before; a playlist deleted from Home leaves Home as it is. A playlist that is already gone counts as deleted. Back, Forward and the queue's name do not lead to a deleted one. A queue made from it plays on.
- **Lengths:** a song "4:05"; everything longer "42m", "1h 18m". All are rounded to the nearest second or minute: 5:42.7 is "5:43". A place in a song is not rounded, its part of a second is dropped.
- **A number beside a heading** counts all there are, not only those shown: "Songs 265".
- **Times gone by:** "today", "yesterday", "3 days ago", "a week ago", "2 weeks ago", from 30 days on "in March", in another year "in March 2025". Queues, and where an unfinished album was left, are finer on the same day: "now" while a queue plays and in the first minute after (for an album "Just now"), "5 minutes ago", "2 hours ago".
- **Details** holds the facts of an album or artist and folds, on all three systems. Open or closed is one setting for all albums and artists, and the app remembers it. It is open until the user first closes it: the facts fill free space and push nothing down. Without any fact there is no Details.
  - It is the system's own part: `AdwExpanderRow` in a boxed list on Linux, `Expander` on Windows, a `DisclosureGroup` in a `GroupBox` on the Mac. A screen reader says "Details" and whether it is open.
  - The genres stand once: under the word "Details" while it is closed, in their row while it is open.
  - On the Mac the picture above it is as large as the window allows, from 210 to 400, and at most 42 % of the page's width without its margins. It keeps 244 free below it for the open Details with the spacing, which fits seven rows, and 88 for the closed one, as for the lines under a playlist's picture; what needs more scrolls. These are fixed, so the picture keeps its size from page to page and never jumps when the facts arrive. In a low window it grows when Details closes.
  - The Mac's box stays close to how the system draws it: as wide as the cover, 24 below it, 12 inside, with no title, line or shadow of our own. The system's grey alone is too faint on dark covers, so white 3 % lies behind the box, with corners of 12. "Details" is 13 regular in secondary ink, its arrow as the system draws it. A value that does not fit ends in dots, and its tooltip has all of it. The labels stand under the arrow. While closed, the genres stand as words, 12 in tertiary ink, cut with dots (Linux and Windows: the first three, as a second line under "Details"). They start where the values start, also when there is only one short genre. While open, they are a row like the others, the only one that wraps: all of them, with commas. Rows are 20 high, 12, labels in tertiary and values in primary ink. A click on the word folds it too.
- **Stopped** says where an unfinished album was left, as the first row of Details: the glyph of the device (14 on Linux), 6, then the time, such as "3 days ago", in the size and ink of the other values. The time starts with a capital: "Yesterday", "In March". Nothing about it stands at the title or the buttons, in any app. While Details is closed it does not show.
  - The row is there only while Play offers to resume the album. An album that is playing, or paused in the live queue, has none, and it goes when the album is finished or started. The time is kept up to date while the page is open.
  - The device's name is the glyph's tooltip. A screen reader says "Stopped, 3 days ago, Work laptop" ("This Computer" and its like for this one). Without a known device the time stands alone at the left edge of the values. Without a known time the device's name stands beside its glyph. Without both there is no row.
- **The year of an album** is the year of its first release: Segno's `originalReleaseDate`, else `year`. It is the same everywhere: under titles, in lists, in search and in the order of a discography. Only the headings of an order by release follow the date Segno sorts by.
- **Each fact stands once on a page.** So the fact Edition, the year of this copy (Segno's `edition.year`, "2012"), shows only when it differs from the year under the title. The edition's title is in that line, not here.
- **A month as a fact:** "Nov 2026".
- **Headings by date** keep their own words: "Today", "Yesterday", "This Week", "Earlier in December", "November".
- **Plays:** "3 · last yesterday", "2 · last in November".

- **Tooltips.** What stands on the page as text is not repeated in a tooltip. A tooltip names a button that has only an icon, adds something (a key, a device, what a click does), or shows the whole of a text that is cut with dots: on Linux and Windows only while it is cut, on the Mac always, because SwiftUI does not say so.

## 9. Motion

- Movement leads the eye and never makes anyone wait; it can be interrupted, and with reduced motion everything changes at once.
- The album colour fades for the whole window. When a song of another album starts, the backdrop may follow the buttons a moment later (REQ-COL-05).
- Mac: when the next album starts, Now Playing's cover fades in place over the old one, together with the colours. So the app loads the next album's large cover and its backdrop ahead. Titles and lists change at once.
- A cover never goes from blurred to sharp on screen.
- Scrolling, seeking, volume, sorting, search results and resizing have no movement.
- Which movements an app has is its own choice (section 10).

## 10. Where the apps differ

Every difference that is wanted stands here, with its reason. "A choice of looks" and "a choice for this app" mean that no rule
of the system asks for it.

### Linux

| Difference | Reason |
|---|---|
| Title case in headings, buttons, menus and tooltips; sentence case in explanations | [GNOME HIG, writing style](https://developer.gnome.org/hig/guidelines/writing-style.html) |
| The line that says the connection was lost has the button Try Again | A banner has a place for one button, and the menu has no such entry |
| "This Computer" in Play On and in tooltips | The plain word; "PC" and "Mac" belong to the other two |
| The large cover of a page and of Now Playing has corners of 12 | As cards in libadwaita |
| Own icons for the quiet speaker, laptop, car and web, on a 16 px grid | Adwaita has none that fits; [GNOME HIG, icons](https://developer.gnome.org/hig/guidelines/ui-icons.html) |
| Selected rows in the album colour, 25 % | libadwaita's own selection, with the album colour as accent (REQ-COL-03) |
| Play on an album, artist or playlist page is neutral; the round button in the player is the one filled with the album colour | A choice of looks |
| Dislike, Skip Album, Shuffle and Repeat never have the album colour | A tinted button with a name means another device |
| DJ, Queues and Show Queue stand beside the window buttons, and the main menu to the left of them. While the queue column is open they stand in the column's title bar, at the same place, and only the main menu stays in the page's. In a window below 780 Queues is only in the column's title bar | They can be reached when the column lies over the page |
| While a DJ's name shows in the column's title bar, the title "Queue" gives way to it. A screen reader still says it | 304 has no room for both |
| The order of a discography is an icon button | A choice of looks |
| The backdrop fades to black over the 320 above the player bar. The bar has no ground and no line of its own. Its glows, edges and darkening have the shapes and strengths of Windows. The cover in it is blurred in Linux' own way, because Windows' way shows faint bands | A choice of looks |
| Covers travel between pages | They show where a page comes from (REQ-MOV-01) |
| Playlists are not a section | A choice for this app |
| The marked section is the one a page belongs to: Albums for an album, Artists for an artist, wherever it was opened. Windows and Mac mark the section the user came from | A choice for this app |

### Windows

| Difference | Reason |
|---|---|
| Sentence case everywhere: "New in library" | [Windows, writing style](https://learn.microsoft.com/en-us/windows/apps/design/style/writing-style) |
| "This PC" in Play On and in tooltips | Windows' own word |
| The large cover of a page and of Now Playing has corners of 8 | Windows rounds with 4 and 8 only: [geometry](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/geometry) |
| Space in a list of songs plays and pauses, where Windows' own lists select the row | A click selects a song and leaves the keyboard on it; the music must still pause then |
| Opening an album, artist or playlist with Enter puts the keyboard on that page's Play; after a click it stays on Play in the player bar | With the keyboard the next step is on the page; after a click Space must still pause |
| Selected rows in white 9 %, without the accent bar of Windows lists | Coloured marks belong to what plays |
| The search box always stands in the middle of the title bar. Settings stands to the left of the DJ, where Linux has its main menu | [Microsoft, title bar](https://learn.microsoft.com/en-us/windows/apps/design/basics/titlebar-design): a search box belongs there, centred to the window |
| Play On has a dot: album colour = plays, grey = paused, ring = offline | A choice of looks |
| The player bar lies on the backdrop with black 38 % and a line of white 6 % on top. The backdrop's own darkening makes it nearly black there | A choice of looks |
| The order button has words | A choice of looks |
| Search has the tabs All, Artists, Albums and Songs above its results. All is the page of section 6. On another tab the first row stands 8 below the tabs' line, the first result has the box, and Enter opens that. The tab stays while the words change; a search begun on another page starts on All | [Microsoft, selector bar](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/selector-bar): it is made for switching between all results and those of one kind |
| On the Albums page the number of albums stands at the right end of the tabs' line, which begins 10 below the title bar, as on Search. When it would come closer than 16 to the last tab, it goes | A line for the number alone takes room from the covers; Linux and the Mac have it beside the order too |
| A title bar with the logo and no name | A choice of looks |
| One picture size per place, but by the pixels it has on the screen at its largest: up to 96 the 192 file, up to 500 the 472 file, up to 960 the 960 file, above that 1440. So rows of 40 to 64, also on an artist's page, have 192 up to 150 %; the large cover of a page has 472 up to 125 %, then 960. Each is decoded near the size it is drawn at. Resizing changes nothing, only a screen with another scale does. Against a blurred cover, a page's own picture is read when the button goes down, and the page waits for it for up to 80 ms | Windows' scaling skips pixels, so a picture much larger than it is drawn shimmers. A small cover is small in memory too, so a larger file would not help the page |

### Mac

| Difference | Reason |
|---|---|
| Title case in menus and headings | [Apple HIG, menus](https://developer.apple.com/design/human-interface-guidelines/menus) |
| "This Mac" in Play On and in tooltips | macOS' own word |
| The backdrop's glow is wider and brighter than on Linux and Windows | The player floats over the page, and its glass needs light behind it |
| While this Mac plays, the capsule shows the speaker for the volume; this Mac's glyph, which opens Play On, comes with the unfolded volume | A choice of looks |
| Selection and default buttons in a fixed grey, not in the album colour | A choice of looks |
| Player capsule of glass instead of a bar, with a trace of the album's hue, nearly black | macOS 26 puts controls on glass that floats over the content |
| Play On has a dot, as on Windows. The line about a lost or offline device stands under the title, in the place of the seek bar | The capsule has one line, and its width is fixed |
| ▶ on a cover, with its ring, stands on the system's glass | A choice of looks |
| With Increase Contrast on, the app stays dark: white in the place of the album colour, a plain backdrop, stronger whites in the player | A choice of looks |
| Section headings in small capitals; large covers have corners of 10 | A choice of looks |
| Rows of a list have the system's picture while they are dragged, not the small one: songs and disc headings on an album's page, albums on an artist's page, and songs in playlists, in the queue and in Now Playing's list. Several selected songs are fanned out with their number | macOS puts a picture of our own at the row's left and bottom edges and cuts off what sticks out |
| The sign-in page has the app's icon, the system's grouped form and a prominent button in the first backdrop colour, over a soft glow of it | The first page shows the app's own colour before any album does; the form stays the system's |
| Play on a page is a neutral capsule with its triangle in the album colour, and Shuffle beside it is one too | A choice of looks |
| In the Queues menu, the live queue is marked only while it plays, with the speaker without waves, or with the glyph of the other device that plays it | A choice for this app |
| The last entry of the Queues menu says "Save Queue as Playlist…" | The same words as in the File menu |
| An artist's menu ends with Show Artist, although a click does the same | A choice for this app |
| In Play On the check stands only while this Mac or another device plays, not while the music is paused | A choice for this app |
| In Now Playing the kind of the album stands above its title, also "Album" for a plain one | A choice for this app |
| About is macOS's own panel with a few lines more, and Copy Diagnostics stands in the Help menu. | The system's part does it; [Apple HIG, the menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar) |
| Closing the window leaves the music running. The Dock icon and the app's name in the Window menu (⌘0) bring it back, and commands that need the window are off until then | As macOS apps do (REQ-MAC-06) |

Album facts (section 8) are the same here as in the other apps, in content and order.

### Browser

For the web player, and for any other player made of HTML, CSS and JavaScript.

**Where the systems differ, a browser does as Linux does:** in the table for Linux above, and wherever another section has a value or a rule for each system. The table and the title bar here come first. Only the title bar follows Windows. Covers that travel between pages are not needed.

"On touch" means that the main pointer cannot hover ([`hover: none`](https://developer.mozilla.org/en-US/docs/Web/CSS/@media/hover)). A mouse used beside it drags as everywhere.

| Difference | Reason |
|---|---|
| The page draws a title bar of its own, below | A page has no window title bar: tabs, address, Back and closing are the browser's |
| "This Browser" in Play On and in tooltips | The browser is the device; another one on the same computer is another device |
| The player's own set of signs, as SVG in the page, for every sign this guide names. New ones are drawn for it or come from a set with a free licence, such as [Fluent](https://github.com/microsoft/fluentui-system-icons) | A page cannot use the system's icons, and SF Symbols and Segoe Fluent Icons may not be sent along |
| On touch, covers have no ▶ and no tooltip. A tap opens the album, and Play is there | Nothing hovers, and a ▶ that is always there would take the place of the marks |
| On touch, a tap on a song plays it (REQ-P-05) | Nothing hovers to show the ▶ of a row, and a selection has no use without keys or dragging |
| On touch, rows have a "…" button at their end and the pages of albums, artists and playlists one after Shuffle. It opens the same menu | Safari on iPhone and iPad does not tell a page of [a long press](https://developer.mozilla.org/en-US/docs/Web/API/Element/contextmenu_event#browser_compatibility) |
| On touch, a finger drags nothing to the queue: Play Next and Add to Queue in the menu add it | A finger that moves scrolls the page, and [not every browser](https://caniuse.com/dragndrop) on phones has dragging |
| On touch, every song and every album heading in the queue has a grip of two lines at its end, after "…"; a song's length gives way to it. It moves the song or the whole block, with the same line where it lands, and the list scrolls at its ends | A finger on the grip does not scroll ([`touch-action`](https://developer.mozilla.org/en-US/docs/Web/CSS/touch-action)), so moving and scrolling never get mixed up |
| Now Playing scrolls when the page is too low for its smallest cover | A page cannot set a smallest window, and a phone on its side is very low |
| Until the first click or key in the page no sound starts. Music sent here before that stays where it was, and a short message with the button Play Here brings it over | [Browsers block it](https://developer.mozilla.org/en-US/docs/Web/Media/Guides/Autoplay) |
| Search has Ctrl+K (⌘K). Of the apps' other keys only those stay that the browser leaves free: Space, Enter, Esc, Delete, the arrows and the menu key | Ctrl+F, Ctrl+L, Ctrl+N, Ctrl+P, Ctrl+S and Ctrl+W are the browser's own |
| No volume on iPhone and iPad, in the bar and in Now Playing. Its place goes to Play On | A page [cannot set it there](https://developer.mozilla.org/en-US/docs/Web/API/HTMLMediaElement/volume#browser_compatibility); the device's own keys do |
| One tab plays. A second one shows only "Segno is open in another tab" and Use This Tab | All tabs of a browser are one device |
| While music plays in this tab, the tab's title is "Song · Artist", else the page's name | The tab is all one sees of the player from another tab |

**The title bar.** Its order is that of Windows: logo, sections (REQ-BRW-01), search box in the middle, main menu, DJ, Queues, Show Queue. There is no Back button. The main menu holds what belongs to the browser and the account, with Sign Out last.
It is 52 high with buttons of 36, on touch 60 with buttons of 44. The queue column starts below it, so nothing in it moves when the column opens.

| Width of the page | Title bar |
|---|---|
| From 1100 | Sections with sign and word; search box 240 |
| 780 to 1099 | Sections as words only, because a sign alone has no tooltip on touch. When the right side needs the room, the search box leaves the middle, then gets shorter, down to about 150 |
| Below 780 | The search box takes the free room, then main menu, DJ and Show Queue. The logo goes, the DJ is only its sign, Queues is in the queue's own bar. The sections stand at the bottom, sign over word, 56 high, below the player bar |

- A DJ's name is at most 100 wide.
- Inside another program's window the page's title bar is the window's: it gets a Back button at the left and room for the window buttons at the right, and its free places [drag the window](https://learn.microsoft.com/en-us/dotnet/api/microsoft.web.webview2.core.corewebview2settings.isnonclientregionsupportenabled).

Drawn by the page itself, beside covers, marks, stars and the backdrop: menus, in the browser's own `popover`, because HTML has no menu with entries, and the grip of the queue, because HTML's own dragging is not made for fingers.

### Drawn by the apps themselves

A new entry needs a reason that no system component meets. "Native instead" names the ones where a system component could do the same job.

| Linux (`linux/src`) | Reason |
|---|---|
| Cover (`widgets/cover.rs`) | `GtkPicture` cannot load late, nor keep the old picture until the next is ready |
| Marks on covers with the ring, and ▶ (`widgets/marks.rs`, `play.rs`) | GNOME has no such marks. The sizes follow the cover, and a page has hundreds of them |
| Stars (`widgets/stars.rs`) | GNOME has no rating control |
| Tiles, shelves, Home's top, albums under headings (`widgets/tiles.rs`, `shelf.rs`, `wall.rs`, `grid.rs`) | `GtkFlowBox` leaves a ragged right edge, `GtkGridView` has no headings, `AdwCarousel` shows one child a page. The rows of `grid.rs` stand in a `GtkListView` |
| Large cover beside the words, and Now Playing (`widgets/detail.rs`, `player/now_playing.rs`) | The cover's size depends on width and height, which no system layout can say |
| Covers of an earlier queue, and the end of Now Playing's list (`widgets/strip.rs`, `fade.rs`) | No system component fades out at its end |
| Covers that travel between pages (`widgets/moving.rs`) | No system component carries something from one page to another |
| Backdrop (`theme/backdrop.rs`) | No system component draws one |
| Output watch (`desktop/outputs.rs`): a pause when headphones go away | Since 0.5.11 WirePlumber pauses players itself when their sink is removed. But headphones pulled out of a socket often leave the sink there, and PulseAudio and older desktops do nothing. The sound server only tells that something changed, not whether the user did it |

| Windows (`windows/Segno`) | Reason | Native instead |
|---|---|---|
| Cover (`Controls/CoverImage.cs`) | `Image` does not keep the old picture until the next is ready | |
| Marks on covers and ▶ (`Controls/AlbumCover.cs`) | Windows has no such marks | |
| Ring of an unfinished album (`Controls/AlbumCover.cs`, `Heard`) | An arc of its own, for the line of 2.5 (section 4) | |
| Columns of a shelf (`Controls/ShelfLayout.cs`) | `UniformGridLayout` is one column short at 125 % | |
| Empty tiles while a shelf loads (`Controls/ShelfPlaceholder.cs`) | They keep the places of the covers | |
| Fades (`Controls/FadingEdges.cs`, `TopFade.xaml`) | XAML has no opacity mask | |
| Output watch (`Services/OutputWatch.cs`): a pause when headphones go away | Windows pauses no app then, and the player goes on with the next output. Windows only tells that something changed, not whether the user did it | |
| Grip of the queue column (`Controls/ResizeGrip.cs`) | WinUI has no splitter | |
| DJ sign (`Controls/DjIcon.cs`) | Apple's symbol may not leave Apple's platforms | |
| Backdrop (`Views/WindowBackdrop.cs`) | Separate layers can show white shards | |
| Round play button (`Themes/Styles.xaml`) | A `Button` with its own disc: the system's shape has a jagged edge as a circle | |
| Seek bar and volume (`Controls/FillBar.cs`) | A filled bar without a thumb: a choice of looks | `Slider` |
| Play with its menu (`Controls/SplitPlayButton.xaml`) | One pill in the album colour with a dark line: a choice of looks | `SplitButton` |
| Sections in the title bar (`Views/TitleNav.cs`) | A plate and a short bar: a choice of looks | `SelectorBar`, as on Albums and Search |

| Mac (`mac/Sources/SegnoApp`) | Reason | Native instead |
|---|---|---|
| Seek bar (`Views/Player/SeekBar.swift`) | It runs by itself in Core Animation, so nothing is drawn each tick, and has no thumb until the pointer is there. `Slider` does neither | |
| Device pill (`Views/Player/CapsuleOutput.swift`, `DevicePill`) | Symbol, name and state of the other device in one button, concentric with the capsule's end. No button style has that shape | |
| Row of a popover (`Views/Player/PopoverParts.swift`, `PopoverRow`) | Name, words and state in one row with a plate under the pointer. A menu's items cannot hold that, and a popover has none | |
| Event watch (`Mac/EventWatch.swift`): Esc in the capsule and in Now Playing, the volume by scroll wheel, and any touch, after which Now Playing waits again before it opens by itself | The capsule never has the keyboard, so `onExitCommand` and `onKeyPress` do not get the key. SwiftUI has no handler for a scroll wheel, nor for whatever a window gets | |
| Window watch (`Mac/PlayerWindow.swift`, `WindowSight`) | SwiftUI's `scenePhase` does not say that the window is covered or in the Dock | |
| Place of a list (`Mac/ListPlace.swift`) | When rows come or go above, `List` keeps the distance from its start, and what the user looks at moves away | |
| Click below the rows (`Mac/EmptyClick.swift`) | A `List` in the sidebar style keeps its selection then, and does not tell of the click | |
| Output watch (`Mac/OutputWatch.swift`): a pause when headphones or AirPods go away | macOS pauses no app then, and the player goes on with the next output. CoreAudio only tells that something changed, not whether the user did it | |
| Covers of an earlier queue (`Views/Queue/QueuesPopover.swift`), and the ends of Now Playing's list (`Views/NowPlaying/UpNextList.swift`) | No system component fades out at its end, except under a bar | |

## 11. Playback buttons

- **Symbols** are the system's own. So the Mac has double arrows for Previous and Next, the others an arrow with a bar.
- **Play and Pause** is the one filled circle, in the album colour (`raw`, symbol `onAccent`). All other playback buttons are flat. The Mac has no circle, only a larger symbol.
- Its size: 40 in the player bar, on Windows 32 like the system's buttons, and 56 in Now Playing.
- Play and Pause have the same weight, in the player and on the buttons of pages.
- Order: Shuffle, Previous, Play, Next, Repeat. While a DJ plays, Dislike and Skip Album take the places of Shuffle and Repeat. These four are quieter than the other three until they are on.
- **On**, for Shuffle and both kinds of Repeat, is a white sign on a plate of white, without the album colour. The plate has the size and shape of the button; no size, place or gap changes. The 1 in the sign tells Repeat This Song from Repeat. Dislike and Skip Album are presses and never have the plate, also not in Dislike's short flash.
- Segno says whether they are on, not the press. The tooltip names the button, not its state: Shuffle; Repeat, Repeat the Queue or Repeat This Song (in each system's case). A screen reader says the name and the state, once. The state comes from the toggle, on the Mac from the value.

| Shuffle and Repeat: sign / plate | Linux | Windows | Mac |
|---|---|---|---|
| Plate | 34 with GNOME's corners in the bar, a circle of 34 in Now Playing | 28 in the bar, 36 in Now Playing, corners 4 | a circle, 26 in the capsule, 34 in Now Playing |
| Off | 55 % / none | 48 % / none | 36 % / none |
| Off, pointer | 55 % / GNOME's own | 100 % / 6 % | 86 % / none |
| On | 100 % / 16 % | 100 % / 16 % | 100 % / 16 % |
| On, pointer | 100 % / 22 % | 100 % / 22 % | 100 % / 22 % |
| On, pressed | 100 % / 28 % | 79 % / 12 % | the system's own |
| On, not available | both dimmed by libadwaita | 36 % / 8 % | both × 0.35 |
| On, high contrast | 16 % and libadwaita's edge | the system's highlight colours | plate 30 %, edge of white 60 %, 1 wide |

- In Now Playing the five buttons stand at equal distances from centre to centre: 88, and less under a small cover (Mac and Windows: (cover − 36) / 4; Linux: a fifth of the column under the cover). In the player bar they stand close together.

| | Linux | Windows (Segoe Fluent Icons) | Mac (SF Symbols) |
|---|---|---|---|
| Play | `media-playback-start-symbolic` | F5B0 | `play.fill` |
| Pause | `media-playback-pause-symbolic` | F8AE | `pause.fill` |
| Previous | `media-skip-backward-symbolic` | E892 | `backward.fill` |
| Next | `media-skip-forward-symbolic` | E893 | `forward.fill` |

## 12. Small windows

**In every app**

- Buttons, their words and the five stars are never cut off, also with the queue open at its widest. Long titles end in dots after two lines, on Windows after one.
- What gives way is decided by the room the row of buttons has, not by the width of the window. When Play, Shuffle and the stars do not fit side by side with their gaps, in this order:
  1. The stars leave the row and stand on a line of their own under the line with year and songs, at the left edge of the title.
  2. Shuffle shows only its icon. Its name stays in the tooltip and for a screen reader.
  3. Only when the room really runs out, Play leaves out the number of the song: "Resume" instead of "Resume Song 10". A screen reader still says the number, and the song's row shows where it goes on.
- All of it comes back when there is room again. The layout follows the widest words Play can have for this album, so it does not change while the music starts or pauses.

**Linux, in addition**

- One width decides: 780 sp. Below it the window has its sections at the bottom, and a page has one column. A page goes by its own width, so it also changes when the queue takes room. Here the stars move together with the column.
- In one column the cover stands beside title, artist, summary and stars; then the buttons, the songs, and Details below the songs.
- The smallest window is 400 × 480.

**Windows, in addition**

- The smallest window is 900 × 640, so two fit side by side on a screen 1920 wide at 100 %.
- One width decides: 1200, or 1500 with Windows' text size at 150 % or more. Below it the sections are signs on every page, with their names as tooltips, and another device in Now Playing is only its glyph and dot. The search box gives way as in section 7. A DJ keeps its name.
- The cover of a page is 42 % of its width, at most 400 and at least 200, and leaves at least 340 for the column beside it.

## 13. Changing something

A new view, mark or word is looked up here first. If the guide has no answer, the answer goes into it before the second app builds it. A difference on one platform goes into section 10 with its reason, or it is not made.
