using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Pages;

/// <summary>An album on a shelf, grid or row: what it says, which marks it carries and what a click or ▶ does.</summary>
public sealed class AlbumItem
{
    private readonly AppServices _services;

    public AlbumItem(AppServices services, Album album)
    {
        _services = services;
        Album = album;
        Open = new RelayCommand(() => services.OpenAlbum(album));
        Play = new RelayCommand(() => services.Actions.Play(album));
        PlayFromStart = new RelayCommand(() => services.Actions.PlayAlbum(album.Id));
        PlayNext = new RelayCommand(() => services.Actions.PlayNext(new Source.OfAlbum(album.Id)));
        AddToQueue = new RelayCommand(() => services.Actions.AddToQueue(new Source.OfAlbum(album.Id)));
        ShowArtist = new RelayCommand(() => services.OpenArtist(ArtistId!, album.ArtistName), () => ArtistId is not null);
    }

    public Album Album { get; }

    /// <summary>What the item shows and does: two with the same key are the same row to a reread.</summary>
    public string Key => $"{Id}\t{Name}\t{ArtistName}\t{CoverId}\t{Album.ReleaseYear}\t{Album.Progress}\t{Album.Resume?.Index}\t{Album.Resume?.PositionMs}\t{Album.UserRating}";

    public string Id => Album.Id;
    public string Name => Album.Name;
    public string ArtistName => Album.ArtistName;
    public string? CoverId => Album.CoverId;
    public string? ArtistId => Album.ArtistId;

    /// <summary>"Dream Theater · 2025" (the year of the release).</summary>
    public string Subtitle => Album.ReleaseYear is { } year && year > 0
        ? string.IsNullOrEmpty(ArtistName) ? $"{year}" : $"{ArtistName} · {year}"
        : ArtistName;

    public int Rating => _services.Music.Rating(Album.Id, Album.UserRating);
    public string RatingText => Rating.ToString();
    public bool HasRating => Rating > 0;

    /// <summary>The live queue's album, or Segno's `progress: playing` until the live state says otherwise.</summary>
    public bool IsPlaying => _services.Music.Now is { } now
        ? now.AlbumId == Album.Id
        : Album.Progress == Progress.Playing;

    public PlayingMark? Mark => IsPlaying ? PlayingMark.Of(_services.Music) : null;

    public bool IsUnfinished => !IsPlaying && Album.Progress == Progress.Unfinished && Album.Resume is not null;

    /// <summary>
    /// The pie on a cover shows only once there is something to see: at least <see cref="PieMinimum"/> of the album. A
    /// barely started album would show an empty ring.
    /// </summary>
    public bool ShowsRing => IsUnfinished && HeardPart >= PieMinimum;

    public const double PieMinimum = 0.10;

    /// <summary>With the album's name, for a screen reader; null where the ring does not show.</summary>
    public string? UnfinishedWords => ShowsRing ? $"Unfinished, {HeardPart * 100:0} %" : null;

    /// <summary>What ▶ on the cover does.</summary>
    public string PlayWords => IsPlaying && !_services.Music.Plays ? "Resume"
        : IsUnfinished && Album.Resume is { } point ? $"Resume song {point.Index + 1}" : "Play";

    /// <summary>There is something to go on with: starting again is then another thing.</summary>
    public bool IsBegun => IsPlaying || IsUnfinished;

    /// <summary>How far the pie goes: the songs before the stop point plus the part of its song heard.</summary>
    public double HeardPart
    {
        get
        {
            if (Album.Resume is not { } point || Album.SongCount == 0) return 0;
            var part = point.SongDurationMs > 0 ? Math.Clamp(point.PositionMs / (double)point.SongDurationMs, 0, 1) : 0;
            return Math.Clamp((point.Index + part) / Album.SongCount, 0, 1);
        }
    }

    public RelayCommand Open { get; }
    /// <summary>Goes on where the album was left.</summary>
    public RelayCommand Play { get; }
    public RelayCommand PlayFromStart { get; }
    public RelayCommand PlayNext { get; }
    public RelayCommand AddToQueue { get; }
    public RelayCommand ShowArtist { get; }

    /// <summary>The readout in a heading row while a wall cover is hovered: "Sunset Mission · today · 1/8".</summary>
    public string RecentReadout(DateTimeOffset now) => Formatting.Facts(Name,
        Album.LastListenedAt.AsTime() is { } at ? Formatting.Relative(at, now) : null,
        IsUnfinished && Album.Resume is { } point ? $"{point.Index + 1}/{Album.SongCount}" : null);

    /// <summary>Best New's readout: "Parasomnia · Dream Theater · 2025".</summary>
    public string HighlightReadout => Formatting.Facts(Name, ArtistName, Album.ReleaseYear?.ToString());
}

public sealed class ArtistItem
{
    public ArtistItem(AppServices services, Artist artist)
    {
        Artist = artist;
        Open = new RelayCommand(() => services.OpenArtist(artist));
        Play = new RelayCommand(() => services.Actions.PlayArtist(artist.Id));
        PlayNewest = new RelayCommand(() => services.Actions.PlayArtist(artist.Id, ArtistOrder.Newest));
        PlayBest = new RelayCommand(() => services.Actions.PlayArtist(artist.Id, ArtistOrder.Best));
        Shuffle = new RelayCommand(() => services.Actions.PlayArtist(artist.Id, shuffle: true));
        PlayNext = new RelayCommand(() => services.Actions.PlayNext(new Source.OfArtist(artist.Id)));
        AddToQueue = new RelayCommand(() => services.Actions.AddToQueue(new Source.OfArtist(artist.Id)));
        _services = services;
    }

    private readonly AppServices _services;

    public Artist Artist { get; }

    public string Key => $"{Artist.Id}\t{Name}\t{CoverId}\t{Artist.Letter}\t{Artist.AlbumCount}\t{Artist.ReleaseCount}\t{string.Join(",", Artist.Genres)}";

    public string Name => Artist.Name;
    public string? CoverId => Artist.CoverId;
    public PlayingMark? Mark => _services.Music.Now?.ArtistId == Artist.Id ? PlayingMark.Of(_services.Music) : null;
    public bool HasNewest => Artist.ReleaseCount > 1;

    /// <summary>"3 albums" under the name in the Artists list.</summary>
    public string AlbumsText => Formatting.Count(Artist.AlbumCount, "album", "albums");

    public RelayCommand Open { get; }
    public RelayCommand Play { get; }
    public RelayCommand PlayNewest { get; }
    public RelayCommand PlayBest { get; }
    public RelayCommand Shuffle { get; }
    public RelayCommand PlayNext { get; }
    public RelayCommand AddToQueue { get; }
}

public sealed class PlaylistItem
{
    public PlaylistItem(AppServices services, Playlist playlist)
    {
        Playlist = playlist;
        _services = services;
        Open = new RelayCommand(() => services.OpenPlaylist(playlist));
        Play = new RelayCommand(() => services.Actions.Play(playlist));
        PlayFromStart = new RelayCommand(() => services.Actions.PlayPlaylist(playlist.Id));
        PlayNext = new RelayCommand(() => services.Actions.PlayNext(new Source.OfPlaylist(playlist.Id)));
        AddToQueue = new RelayCommand(() => services.Actions.AddToQueue(new Source.OfPlaylist(playlist.Id)));
    }

    private readonly AppServices _services;

    public Playlist Playlist { get; }

    /// <summary>The live queue was started from it.</summary>
    public PlayingMark? Mark => _services.Music.Queue is { Now: not null } queue && queue.PlaylistId == Playlist.Id
        ? PlayingMark.Of(_services.Music) : null;

    /// <summary>What ▶ on its picture does.</summary>
    public string PlayWords => Mark is not null && !_services.Music.Plays ? "Resume" : "Play";

    public string Key => $"{Playlist.Id}\t{Playlist.Version}\t{Name}\t{CoverId}\t{Facts}";

    public string Name => Playlist.Name;

    public string? CoverId => Playlist.CoverId;

    /// <summary>"11 songs · 48m".</summary>
    public string Facts => Formatting.Facts(
        Formatting.Count(Playlist.SongCount, "song", "songs"), Formatting.Collection(Playlist.DurationMs));

    public RelayCommand Open { get; }
    public RelayCommand Play { get; }
    public RelayCommand PlayFromStart { get; }
    public RelayCommand PlayNext { get; }
    public RelayCommand AddToQueue { get; }
}

/// <summary>A song row (album, playlist or search): numbers, texts and what a double-click plays.</summary>
public sealed class SongItem
{
    public SongItem(AppServices services, Song song, Action<SongItem> play)
    {
        Song = song;
        _services = services;
        Siblings = [this];
        Play = new RelayCommand(() => play(this));
        PlayNext = new RelayCommand(() => services.Actions.PlayNext(new Source.OfSongs([song.Id])));
        AddToQueue = new RelayCommand(() => services.Actions.AddToQueue(new Source.OfSongs([song.Id])));
        ShowAlbum = new RelayCommand(
            () => services.OpenAlbum(song.AlbumId!, song.AlbumName, song.CoverId),
            () => song.AlbumId is not null);
        ShowArtist = new RelayCommand(() => services.OpenArtist(song.ArtistId!, song.ArtistName),
            () => song.ArtistId is not null);
    }

    public Song Song { get; }
    public string Key => $"{Id}\t{Number}\t{Song.AlbumId}\t{Song.ArtistId}\t{Title}\t{Subtitle}\t{Length}\t{CoverId}";
    public string Id => Song.Id;
    public string Title => Song.Title;
    public string? CoverId => Song.CoverId;
    public string Number => Song.Track is { } track and > 0 ? track.ToString() : "–";
    public string Length => Formatting.SongLength(Song.DurationMs);

    /// <summary>"0:58 of 3:22" while the live queue is paused in it, from its first full second on. A queue that ran to its end is not paused at the end of
    /// its last song.</summary>
    public string? Stopped => _services.Music is { Plays: false, Queue.Finished: false, PositionMs: >= 1000 } music && music.Now?.SongId == Song.Id
        ? Formatting.PlaceOfLength(music.PositionMs, (long)Song.DurationMs) : null;

    /// <summary>"artist · album".</summary>
    public string Subtitle => Formatting.Facts(Song.ArtistName, Song.AlbumName);

    public PlayingMark? Mark => _services.Music.Now?.SongId == Song.Id ? PlayingMark.Of(_services.Music) : null;

    public RelayCommand Play { get; }
    public RelayCommand PlayNext { get; }
    public RelayCommand AddToQueue { get; }
    public RelayCommand ShowAlbum { get; }
    public RelayCommand ShowArtist { get; }

    private readonly AppServices _services;

    /// <summary>The songs of the list this one is in, in list order, for selecting a run (SongSelection). The page
    /// that builds the list sets it; alone, a song is its own list.</summary>
    public IReadOnlyList<SongItem> Siblings { get; set; }

    /// <summary>Its place in that list.</summary>
    public int Index
    {
        get
        {
            for (var i = 0; i < Siblings.Count; i++)
                if (ReferenceEquals(Siblings[i], this)) return i;
            return 0;
        }
    }

    /// <summary>Play next / Add to queue for several songs at once (a selection), in their order.</summary>
    public void PlayNextAll(IReadOnlyList<SongItem> songs) =>
        _services.Actions.PlayNext(new Source.OfSongs(songs.Select(item => item.Id).ToList()));

    public void AddAllToQueue(IReadOnlyList<SongItem> songs) =>
        _services.Actions.AddToQueue(new Source.OfSongs(songs.Select(item => item.Id).ToList()));

    /// <summary>Makes <paramref name="songs"/> one list (Siblings) and hands it back.</summary>
    public static IReadOnlyList<SongItem> Link(IReadOnlyList<SongItem> songs)
    {
        foreach (var song in songs) song.Siblings = songs;
        SongSelection.Relinked(songs);
        return songs;
    }
}

/// <summary>A song row of a list whose rows carry their own context (playlist, search).</summary>
public sealed record SongRow(SongItem Item);

/// <summary>A song of the search results.</summary>
/// <param name="Best">Enter in the search box opens its album.</param>
public sealed record SearchSongRow(SongItem Item, bool Best);
