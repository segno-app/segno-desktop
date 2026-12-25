using Segno.Core;
using Segno.Client;
using Segno.WinUI.Pages;

namespace Segno.WinUI.Services;

/// <summary>
/// What a drag inside the app carries: songs of the queue that move in it, or something from the library. In-process only:
/// drags never leave the app, so the drag in progress is kept here rather than in the data package.
/// </summary>
public sealed record AppDrag
{
    private AppDrag() { }

    /// <summary>A library drag in progress (an album or an artist from a page), for the queue to read.</summary>
    public static AppDrag? Current { get; set; }

    /// <summary>Songs of the queue on screen.</summary>
    public IReadOnlyList<QueueEntry> Entries { get; private init; } = [];

    /// <summary>From the library.</summary>
    public Songs? Songs { get; private init; }

    /// <summary>At the pointer, with the cover (Views/DragPicture.cs).</summary>
    public string Title { get; private init; } = "";
    public string? CoverId { get; private init; }
    public bool IsArtist => Songs is Songs.Artist;

    public bool IsMove => Entries.Count > 0;

    /// <param name="heading">The album's or the disc's, when only that is dragged.</param>
    public static AppDrag Moving(IReadOnlyList<QueueEntry> entries, string? heading) => new()
    {
        Entries = entries, CoverId = entries[0].Song?.CoverId,
        Title = heading ?? (entries.Count == 1 ? entries[0].Title : Formatting.Count(entries.Count, "song", "songs")),
    };

    public static AppDrag ForAlbum(AlbumItem album) => ForAlbum(album.Id, album.Name, album.CoverId);

    public static AppDrag ForAlbum(string id, string name, string? cover) => Adding(new Songs.Album(id), name, cover);

    public static AppDrag ForDisc(string albumId, int disc, string title, string? cover) =>
        Adding(new Songs.Disc(albumId, (uint)disc), title, cover);

    public static AppDrag ForPlaylist(string id, string name, string? cover) => Adding(new Songs.Playlist(id), name, cover);

    public static AppDrag ForArtist(ArtistItem artist) => ForArtist(artist.Artist.Id, artist.Name, artist.CoverId);

    public static AppDrag ForArtist(string id, string name, string? cover) => Adding(MusicActions.AllOf(id), name, cover);

    /// <summary>A row, or the selected rows in list order: with the first one's cover.</summary>
    public static AppDrag ForSongs(IReadOnlyList<(string Id, string Title)> songs, string? cover) => Adding(
        new Songs.Ids(songs.Select(song => song.Id).ToArray()),
        songs.Count == 1 ? songs[0].Title : Formatting.Count(songs.Count, "song", "songs"), cover);

    private static AppDrag Adding(Songs songs, string title, string? cover) => new() { Songs = songs, Title = title, CoverId = cover };
}
