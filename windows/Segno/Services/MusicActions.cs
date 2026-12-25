using Segno.Core;
using Segno.Client;

namespace Segno.WinUI.Services;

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

    /// <summary>For the queue: all music of an artist.</summary>
    public static Songs AllOf(string artistId) => new Songs.Artist(artistId, ArtistOrder.Discography, false);

    public void PlayNext(Songs songs) => Music.Press(new Press.PlayNext(songs));

    public void AddToQueue(Songs songs) => Music.Press(new Press.Append(songs));

    /// <summary>Into the gap before <paramref name="gap"/> of the queue on screen.</summary>
    public void Insert(Songs songs, int gap) => Music.Press(new Press.Insert(songs, (uint)gap,
        Music.Entries.ElementAtOrDefault(gap - 1)?.SongId, Music.Entries.ElementAtOrDefault(gap)?.SongId));
}
