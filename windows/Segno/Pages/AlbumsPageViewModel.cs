using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.Threading;

namespace Segno.WinUI.Pages;

public sealed class AlbumsPageViewModel : LibraryPage
{
    public sealed record SortOption(string Title, AlbumOrder Order);

    public static readonly IReadOnlyList<SortOption> Sorts =
    [
        new("Recently added", AlbumOrder.Added),
        new("Recent releases", AlbumOrder.Released),
        new("Best new", AlbumOrder.BestNew),
        new("Recently played", AlbumOrder.Played),
        new("Title", AlbumOrder.Title),
    ];

    private const string SortKey = "albums-sort";
    // The grid: 7 columns, 16 apart, at 1280 wide.
    private const double MinimumTile = 120;
    private const double Gap = 16;
    private const double TileStep = 1;

    /// <summary>Each with the heading it stands under.</summary>
    private IReadOnlyList<(AlbumItem Item, string Heading)> _albums = [];
    private readonly RowList _rows = new();
    private int _sortIndex;
    private bool _loaded;
    /// <summary>Only the beginning is there. <see cref="_total"/> is how many the whole list has, if Segno says it.</summary>
    private bool _isStart;
    private uint? _total;
    private int _columns;
    private double _tile;
    private double _gap = Gap;
    private readonly DispatcherTimer _midnight = new() { IsRepeating = false };

    public AlbumsPageViewModel(AppServices services) : base(services)
    {
        var remembered = LocalSettings.Get(SortKey);
        _sortIndex = Math.Max(0, Sorts.ToList().FindIndex(sort => sort.Order.ToString() == remembered));
        _midnight.Tick += (_, _) => Outdated();
        _ = LoadAsync();
    }

    public override string Title => "Albums";

    public RowMetrics Metrics { get; } = new();
    public RowList Rows => _rows;

    public IReadOnlyList<SortOption> SortOptions => Sorts;

    public int SortIndex
    {
        get => _sortIndex;
        set
        {
            if (value < 0 || value == _sortIndex) return;
            _sortIndex = value;
            LocalSettings.Set(SortKey, Sorts[value].Order.ToString());
            Raise();
            _albums = [];
            _loaded = _isStart = false;
            Rebuild();
            _ = LoadAsync();
        }
    }

    /// <summary>"2,000 albums".</summary>
    public string CountText => !_isStart ? Formatting.Count(_albums.Count, "album", "albums")
        : _total is { } total ? Formatting.Count((int)total, "album", "albums") : "";

    public bool IsEmptyShown => _loaded && _albums.Count == 0 && !HasFailure;
    public override bool IsLoadingFirst => !_loaded && !HasFailure;

    protected override bool HasContent => _loaded;

    protected override void OnSizeChanged()
    {
        var columns = Math.Max(2, (int)((ContentWidth + Gap) / (MinimumTile + Gap)));
        var exact = (ContentWidth - (columns - 1) * Gap) / columns;
        var tile = Math.Floor(exact / TileStep) * TileStep;
        var gap = (ContentWidth - columns * tile) / (columns - 1);
        _tile = tile;
        _gap = gap;
        Metrics.Set(tile, gap);
        // The same number of columns: the rows on screen follow Metrics; only a new column count builds the rows again.
        if (columns == _columns && _rows.Count > 0) return;
        _columns = columns;
        Rebuild();
    }

    protected override async Task ReadAsync(bool quiet, CancellationToken token)
    {
        var order = Sorts[_sortIndex].Order;
        if (!_loaded)
        {
            var start = await Services.Core.AlbumsStart(order, new LocalZone());
            if (token.IsCancellationRequested) return;
            _isStart = true;
            _total = start.Total;
            Show(start.Albums);
        }
        SortedAlbum[] albums;
        try
        {
            albums = await Services.Core.Albums(order, new LocalZone());
        }
        catch (ReadException) when (_isStart && !token.IsCancellationRequested)
        {
            RetrySoon();
            return;
        }
        if (token.IsCancellationRequested) return;
        _isStart = false;
        Show(albums);
        // "Today" and "This week" move on at midnight.
        _midnight.Stop();
        _midnight.Interval = DateTime.Today.AddDays(1) - DateTime.Now + TimeSpan.FromSeconds(1);
        _midnight.Start();
    }

    private void Show(IEnumerable<SortedAlbum> albums)
    {
        var reread = _loaded;
        _albums = albums.Select(sorted => (new AlbumItem(Services, sorted.Album), Words.Of(sorted.Heading))).ToList();
        _loaded = true;
        Failure = null;
        Rebuild(reread);
    }

    public override void Detach()
    {
        base.Detach();
        _midnight.Stop();
    }

    /// <summary><paramref name="reread"/>: only rows that differ are replaced; a new order or column count builds all.</summary>
    private void Rebuild(bool reread = false)
    {
        foreach (var name in new[] { nameof(CountText), nameof(IsEmptyShown), nameof(IsLoadingFirst) }) Raise(name);
        var rows = _columns > 0 ? BuildRows() : [];
        if (!reread)
        {
            _rows.ReplaceAll(rows);
            return;
        }
        _rows.Merge(rows, row => row is AlbumTileRow tiles
            ? string.Join('\n', tiles.Tiles.Select(tile => tile.Item.Key))
            : row.ToString()!);
    }

    private List<object> BuildRows()
    {
        var rows = new List<object>();
        var isLetter = Sorts[_sortIndex].Order == AlbumOrder.Title;
        var start = 0;
        while (start < _albums.Count)
        {
            var heading = _albums[start].Heading;
            var end = start + 1;
            while (end < _albums.Count && _albums[end].Heading == heading) end++;
            if (heading.Length > 0) rows.Add(new HeadingRow(heading, isLetter));
            foreach (var row in _albums.Skip(start).Take(end - start).Chunk(_columns))
                rows.Add(new AlbumTileRow(row.Select(album => new AlbumTile(album.Item, _tile)).ToList(), _gap, Metrics: Metrics));
            start = end;
        }
        return rows;
    }
}
