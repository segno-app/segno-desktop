using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Pages;

public enum SearchKind { Artists, Albums, Songs }

/// <summary>"Albums 31" and "Show all" while there are more than shown (the Artists, Albums and Songs tabs).</summary>
/// <param name="Total">How many Segno found.</param>
public sealed record SearchHeadingRow(string Title, int Total, RelayCommand? ShowAll);

/// <summary>Artists or albums side by side, in equal columns.</summary>
/// <param name="Items">All <see cref="ArtistItem"/> or all <see cref="AlbumItem"/>.</param>
/// <param name="Best">Enter opens the first one.</param>
public sealed record SearchTilesRow(IReadOnlyList<object> Items, int Columns, bool Best);

/// <summary>The search page: the All / Artists / Albums / Songs tabs. All has the three kinds below each other.</summary>
public sealed class SearchPageViewModel : LibraryPage
{
    public const double Gap = 16;
    private const double MinimumTile = 280;
    private const int TileRows = 2;
    private const int FirstSongs = 20;

    private readonly RowList _rows = new();
    private string _query;
    private Found _results = new([], [], [], 0, 0, 0, null);
    /// <summary>The words <see cref="_results"/> answers.</summary>
    private string _answered = "";
    /// <summary>Enter was pressed before the answer came.</summary>
    private bool _opens;
    private SearchKind? _tab;
    private bool _have;
    private bool _readingMore;

    public SearchPageViewModel(AppServices services, string query) : base(services)
    {
        _query = query;
        _ = LoadAsync();
    }

    public override string Title => "Search";
    public RowList Rows => _rows;

    public string Query
    {
        get => _query;
        set
        {
            if (!Set(ref _query, value)) return;
            _opens = false;
            _ = LoadAsync();
        }
    }

    public static IReadOnlyList<string> Tabs { get; } = ["All", "Artists", "Albums", "Songs"];

    /// <summary>0 = All, then Artists, Albums, Songs.</summary>
    public int TabIndex
    {
        get => _tab is { } kind ? (int)kind + 1 : 0;
        set
        {
            var tab = value <= 0 ? (SearchKind?)null : (SearchKind)(value - 1);
            if (tab == _tab) return;
            _tab = tab;
            Raise();
            Rebuild();
            FromTop?.Invoke();
            _ = ReadMore();
        }
    }

    public override bool IsLoadingFirst => !_have && !HasFailure;

    protected override bool HasContent => _have && _answered == _query.Trim();

    /// <summary>Other words or another tab: the list begins at its top.</summary>
    public event Action? FromTop;

    private int _columns;

    private int Columns => Math.Clamp((int)((ContentWidth + Gap) / (MinimumTile + Gap)), 1, 3);

    /// <summary>The rows follow the width by themselves; only another number of columns builds them again.</summary>
    protected override void OnSizeChanged()
    {
        if (Columns != _columns) Rebuild();
    }

    /// <summary>A page that opens by itself long after Enter would surprise.</summary>
    protected override void OnFailed() => _opens = false;

    protected override async Task ReadAsync(bool quiet, CancellationToken token)
    {
        var query = _query.Trim();
        var results = await Services.Core.Search(query);
        // The tab is as long as it was, so its scroll place stays.
        if (quiet && _tab is { } tab && query == _answered)
            for (var before = Loaded(_results, tab); Loaded(results, tab) < before && await Longer(results, query, tab) is { } longer;)
            {
                if (token.IsCancellationRequested) return;
                results = longer;
            }
        if (token.IsCancellationRequested) return;
        var others = query != _answered;
        (_results, _answered) = (results, query);
        _have = true;
        Raise(nameof(IsLoadingFirst));
        Raise(nameof(FoundNothing));
        Raise(nameof(FoundSomething));
        Raise(nameof(NothingWords));
        Failure = null;
        Rebuild(reread: quiet);
        if (others) FromTop?.Invoke();
        var opens = _opens && IsOnScreen;
        _opens = false;
        if (opens) OpenBest();
        // Read again, the list keeps its length: the view alone knows whether its end is near.
        else if (!quiet) _ = ReadMore();
    }

    /// <summary>The page then says so once, in the place of its tabs.</summary>
    public bool FoundNothing => _have && _results.Artists.Length + _results.Albums.Length + _results.Songs.Length == 0;
    public bool FoundSomething => !FoundNothing;
    public string NothingWords => $"No results for “{_answered}”";

    private const int Step = 100;

    private static int Loaded(Found found, SearchKind kind) => kind switch
    {
        SearchKind.Artists => found.Artists.Length,
        SearchKind.Albums => found.Albums.Length,
        _ => found.Songs.Length,
    };

    private static int Total(Found found, SearchKind kind) => (int)(kind switch
    {
        SearchKind.Artists => found.ArtistsTotal,
        SearchKind.Albums => found.AlbumsTotal,
        _ => found.SongsTotal,
    });

    /// <summary>With the next ones of a kind; null when there are none. Segno sorts equal matches by their plays, so a play
    /// between two steps can bring one again.</summary>
    private async Task<Found?> Longer(Found found, string query, SearchKind kind)
    {
        if (Loaded(found, kind) >= Total(found, kind)) return null;
        var asked = kind switch { SearchKind.Artists => FoundKind.Artists, SearchKind.Albums => FoundKind.Albums, _ => FoundKind.Songs };
        var more = await Services.Core.SearchMore(query, asked, (uint)Loaded(found, kind), Step);
        var longer = found with
        {
            Artists = [.. found.Artists.Concat(more.Artists).DistinctBy(artist => artist.Id)],
            Albums = [.. found.Albums.Concat(more.Albums).DistinctBy(album => album.Id)],
            Songs = [.. found.Songs.Concat(more.Songs).DistinctBy(song => song.Id)],
        };
        return Loaded(longer, kind) > Loaded(found, kind) ? longer : null;
    }

    /// <summary>The next ones of the tab, whose view asks for them when little is left below the window.</summary>
    public async Task ReadMore()
    {
        if (_readingMore || !_have || _tab is not { } kind) return;
        _readingMore = true;
        var before = _results;
        var again = false;
        try
        {
            var longer = await Longer(before, _answered, kind);
            var dropped = !ReferenceEquals(before, _results);
            again = dropped || _tab != kind;
            if (longer is not null && !dropped)
            {
                _results = longer;
                Rebuild(reread: true);
            }
        }
        catch (ReadException)
        {
            // The view asks again when it is scrolled.
        }
        finally
        {
            _readingMore = false;
        }
        // Another answer or another tab came meanwhile, and its own call found this one busy.
        if (again) await ReadMore();
    }

    /// <summary>The kind whose first result is in the box, and which Enter opens: on All the one the core chose, on
    /// another tab its own. A song without an album has nothing to open.</summary>
    private SearchKind? Best => _tab switch
    {
        null => _results.Best switch
        {
            FoundKind.Artists => SearchKind.Artists,
            FoundKind.Albums => SearchKind.Albums,
            FoundKind.Songs => SearchKind.Songs,
            _ => null,
        },
        SearchKind.Songs => _results.Songs.FirstOrDefault()?.AlbumId is null ? null : SearchKind.Songs,
        { } tab => Loaded(_results, tab) > 0 ? tab : null,
    };

    /// <summary>Enter: opens what is in the box, and never plays. Before the answer is there it waits for it, and after a
    /// failed search it searches again.</summary>
    public void OpenBest()
    {
        _opens = _answered != _query.Trim();
        if (_opens)
        {
            if (HasFailure) Reload();
            return;
        }
        switch (Best)
        {
            case SearchKind.Artists:
                Services.OpenArtist(_results.Artists[0]);
                break;
            case SearchKind.Albums:
                Services.OpenAlbum(_results.Albums[0]);
                break;
            case SearchKind.Songs when _results.Songs[0] is { AlbumId: { } album } song:
                Services.OpenAlbum(album, song.AlbumName, song.CoverId);
                break;
        }
    }

    private RelayCommand? ShowAll(SearchKind kind, int shown) =>
        Total(_results, kind) > shown ? new RelayCommand(() => TabIndex = (int)kind + 1) : null;

    /// <summary><paramref name="reread"/>: only rows that differ are replaced; a new search, a new tab or another number of columns builds all.</summary>
    private void Rebuild(bool reread = false)
    {
        if (!_have || ContentWidth <= 0) return;
        var rows = new List<object>();
        if (FoundNothing)
        {
            Show(rows, reread: false);
            return;
        }
        _columns = Columns;
        var best = Best;
        void AddTiles(SearchKind kind, IEnumerable<object> items)
        {
            foreach (var row in items.Chunk(_columns).Select((chunk, at) => new SearchTilesRow(chunk, _columns, at == 0 && best == kind))) rows.Add(row);
        }
        void AddSongs(IEnumerable<Song> songs)
        {
            foreach (var (song, at) in SongItem.Link(songs.Select(Song).ToList()).Select((song, at) => (song, at))) rows.Add(new SearchSongRow(song, at == 0 && best == SearchKind.Songs));
        }
        void AddHeading(SearchKind kind, int most)
        {
            if (Loaded(_results, kind) > 0) rows.Add(new SearchHeadingRow(kind.ToString(), Total(_results, kind), ShowAll(kind, Math.Min(most, Loaded(_results, kind)))));
        }
        var artists = _results.Artists.Select(artist => new ArtistItem(Services, artist));
        var albums = _results.Albums.Select(album => new AlbumItem(Services, album));
        switch (_tab)
        {
            case null:
                var most = TileRows * _columns;
                AddHeading(SearchKind.Artists, most);
                AddTiles(SearchKind.Artists, artists.Take(most));
                AddHeading(SearchKind.Albums, most);
                AddTiles(SearchKind.Albums, albums.Take(most));
                AddHeading(SearchKind.Songs, FirstSongs);
                AddSongs(_results.Songs.Take(FirstSongs));
                break;
            case SearchKind.Artists:
                AddTiles(SearchKind.Artists, artists);
                break;
            case SearchKind.Albums:
                AddTiles(SearchKind.Albums, albums);
                break;
            case SearchKind.Songs:
                AddSongs(_results.Songs);
                break;
        }
        if (rows.Count == 0) rows.Add(new NoMatchRow($"No {Tabs[TabIndex].ToLowerInvariant()} found."));
        Show(rows, reread);
    }

    private void Show(List<object> rows, bool reread)
    {
        if (!reread)
        {
            _rows.ReplaceAll(rows);
            return;
        }
        _rows.Merge(rows, RowKey);
        SongItem.Link(_rows.OfType<SearchSongRow>().Select(row => row.Item).ToList());
    }

    private static string RowKey(object row) => row switch
    {
        SearchHeadingRow heading => $"heading\t{heading.Title}\t{heading.Total}\t{heading.ShowAll is not null}",
        SearchTilesRow tiles => $"tiles\t{tiles.Columns}\t{tiles.Best}\t" + string.Join('\n', tiles.Items.Select(item => item is AlbumItem album ? "album\t" + album.Key : "artist\t" + ((ArtistItem)item).Key)),
        SearchSongRow song => $"song\t{song.Best}\t{song.Item.Key}",
        _ => row.ToString()!,
    };

    private SongItem Song(Song song) => new(Services, song, s => Services.Actions.PlaySong(s.Id));
}
