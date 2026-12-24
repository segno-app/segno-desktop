using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Pages;

public sealed record PlaylistHeaderRow(PlaylistPageViewModel Page);

public sealed class PlaylistPageViewModel : LibraryPage
{
    private readonly RowList _rows = new();
    private Playlist _playlist;
    private IReadOnlyList<Song> _songs = [];
    private bool _loaded;

    /// <summary>The playlist, dragged by its picture.</summary>
    public Segno.WinUI.Services.AppDrag Drag() => Segno.WinUI.Services.AppDrag.ForPlaylist(_playlist.Id, _playlist.Name, CoverId);

    public PlaylistPageViewModel(AppServices services, Playlist playlist) : base(services)
    {
        _playlist = playlist;
        PlayPrimary = new RelayCommand(() => Services.Actions.Play(_playlist));
        PlayNext = new RelayCommand(() => Services.Actions.PlayNext(new Source.OfPlaylist(_playlist.Id)));
        AddToQueue = new RelayCommand(() => Services.Actions.AddToQueue(new Source.OfPlaylist(_playlist.Id)));
        Shuffle = new RelayCommand(() => Services.Actions.Shuffle(_songs, _playlist.Name));
        ShowColour();
        Rebuild();
        _ = LoadAsync();
    }

    public override string Title => _playlist.Name;
    public RowList Rows => _rows;
    public string PlaylistId => _playlist.Id;
    public string PlaylistName => _playlist.Name;
    public string? CoverId => _playlist.CoverId;
    public RelayCommand Shuffle { get; }
    public bool IsEmptyShown => _loaded && _songs.Count == 0;
    public bool HasSongs => _playlist.SongCount > 0;

    /// <summary>The user's own playlist: it has a menu beside Shuffle, to delete it.</summary>
    public bool IsOwn => !_playlist.ReadOnly;

    /// <summary>The playlist as this page read it last, for its menu.</summary>
    public PlaylistItem Item => new(Services, _playlist);

    public RelayCommand PlayPrimary { get; }
    public RelayCommand PlayNext { get; }
    public RelayCommand AddToQueue { get; }

    /// <summary>What its owner wrote about it, under the picture.</summary>
    public string Comment => _playlist.Comment ?? "";

    /// <summary>"11 songs · 48m · from 5 albums".</summary>
    public string HeaderLine
    {
        get
        {
            var albums = _songs.Select(s => s.AlbumId).Where(id => id is not null).Distinct().Count();
            return Formatting.Facts(Formatting.Count(_playlist.SongCount, "song", "songs"), Formatting.Collection(_playlist.DurationMs),
                albums > 0 ? $"from {Formatting.Count(albums, "album", "albums")}" : null);
        }
    }

    protected override bool HasContent => _loaded;

    protected override async Task ReadAsync(bool quiet, CancellationToken token)
    {
        var page = await Services.Core.Playlist(_playlist.Id);
        if (token.IsCancellationRequested) return;
        _playlist = page.Playlist;
        _songs = page.Songs;
        _loaded = true;
        Failure = null;
        ShowColour();
        Rebuild();
        foreach (var name in new[]
        {
            nameof(Title), nameof(PlaylistName), nameof(CoverId), nameof(Comment), nameof(HeaderLine), nameof(IsEmptyShown),
            nameof(HasSongs), nameof(IsOwn),
        })
        {
            Raise(name);
        }
    }

    private void ShowColour() => Show(new Showing.Own(_playlist.Cover, _playlist.Accent));

    private void Rebuild()
    {
        var rows = new List<object> { new PlaylistHeaderRow(this) };
        var items = SongItem.Link(_songs.Select(song =>
            new SongItem(Services, song, item => Services.Actions.PlayPlaylist(_playlist.Id, item.Index))).ToList());
        foreach (var item in items) rows.Add(new SongRow(item));
        _rows.Merge(rows, row => row is SongRow song ? song.Item.Key : "header");
        SongItem.Link(_rows.OfType<SongRow>().Select(row => row.Item).ToList());
    }
}
