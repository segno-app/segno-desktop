using Segno.Core;
using Segno.Client;

namespace Segno.WinUI.Services;

/// <summary>Something from the library that can go into the queue.</summary>
public abstract record Source
{
    /// <param name="Disc">Only this one.</param>
    public sealed record OfAlbum(string Id, int? Disc = null) : Source;

    public sealed record OfPlaylist(string Id) : Source;

    public sealed record OfArtist(string Id) : Source;

    public sealed record OfSongs(IReadOnlyList<string> Ids) : Source;
}

/// <summary>What a ▶, a menu or a drop does with something from the library.</summary>
public sealed class MusicActions(AppServices services)
{
    /// <summary>Segno takes at most so many characters for a queue's name.</summary>
    private const int LongestName = 100;

    private Music Music => services.Music;

    /// <summary>An unfinished album goes on where it was left, and the one that is on already keeps its place.</summary>
    public void Play(Album album)
    {
        if (Music.Now?.AlbumId == album.Id) GoOn();
        else if (album.Resume is { } place) PlayAlbum(album.Id, (int)place.Index, (long)place.PositionMs);
        else PlayAlbum(album.Id);
    }

    /// <summary>The one that is on already keeps its place.</summary>
    public void Play(Playlist playlist)
    {
        if (Music.Queue?.PlaylistId == playlist.Id) GoOn();
        else PlayPlaylist(playlist.Id);
    }

    private void GoOn()
    {
        if (!Music.Plays) Music.Press(new Press.Play());
    }

    /// <summary>An album of which only the id is known (the jump list): it may be unfinished, or on already.</summary>
    public async Task PlayAsync(string albumId)
    {
        try
        {
            Play((await services.Core.Album(albumId)).Album);
        }
        catch (ReadException error)
        {
            services.Shell.Playback.Say(Words.Of(error));
        }
    }

    public void PlayAlbum(string id, int index = 0, long positionMs = 0) => Music.Load(new Load.Album(id), index, positionMs);

    public void PlayPlaylist(string id, int index = 0) => Music.Load(new Load.Playlist(id), index);

    public void PlaySong(string id) => Music.Load(new Load.Songs([id], null));

    public void PlayArtist(string id, ArtistOrder order = ArtistOrder.Discography, bool shuffle = false) =>
        Music.Load(new Load.Artist(id, order, shuffle));

    /// <summary>The songs in any order. The queue is not in shuffle mode then: it has an order of its own.</summary>
    public void Shuffle(IEnumerable<Song> songs, string name)
    {
        var ids = songs.Select(song => song.Id).ToArray();
        if (ids.Length == 0) return;
        Random.Shared.Shuffle(ids);
        Music.Load(new Load.Songs(ids, name.Length > LongestName ? name[..LongestName] : name));
    }

    public void PlayNext(Source source) => _ = EnqueueAsync(source, songs => Music.Press(new Press.PlayNext(songs)));

    public void AddToQueue(Source source) => _ = EnqueueAsync(source, songs => Music.Press(new Press.Append(songs)));

    /// <summary>Into the gap before <paramref name="gap"/> of the queue on screen.</summary>
    public void Insert(Source source, int gap)
    {
        // The gap as it is now: the songs of an album are read first, and the queue may change meanwhile.
        var (before, after) = (Music.Entries.ElementAtOrDefault(gap - 1)?.SongId, Music.Entries.ElementAtOrDefault(gap)?.SongId);
        _ = EnqueueAsync(source, songs => Music.Press(new Press.Insert(songs, (uint)gap, before, after)));
    }

    private async Task EnqueueAsync(Source source, Action<Songs> press)
    {
        try
        {
            press(await SongsOfAsync(source));
        }
        catch (ReadException error)
        {
            services.Shell.Playback.Say(Words.Of(error));
        }
    }

    /// <summary>The songs of an album or a playlist have to be read first.</summary>
    private async Task<Songs> SongsOfAsync(Source source)
    {
        switch (source)
        {
            case Source.OfAlbum album:
                var songs = (await services.Core.Album(album.Id)).Songs;
                return Ids(album.Disc is { } disc ? songs.Where(song => (song.Disc ?? 1) == disc) : songs);
            case Source.OfPlaylist playlist: return Ids((await services.Core.Playlist(playlist.Id)).Songs);
            case Source.OfArtist artist: return new Songs.Artist(artist.Id, ArtistOrder.Discography, false);
            default: return new Songs.Ids([.. ((Source.OfSongs)source).Ids]);
        }

        static Songs Ids(IEnumerable<Song> songs) => new Songs.Ids(songs.Select(song => song.Id).ToArray());
    }
}
