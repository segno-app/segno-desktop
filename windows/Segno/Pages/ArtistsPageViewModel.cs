using System.Globalization;
using System.Text;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;

namespace Segno.WinUI.Pages;

/// <summary>Recently played artists; <paramref name="Spacing"/> follows a resize in place (Gap: the space between pictures).</summary>
public sealed record ArtistShelfRow(Shelf<ArtistItem, ArtistCell> Shelf, double Item, RowMetrics Spacing);

public sealed record ArtistCell(ArtistItem Item, double Width);

/// <summary>"ALL ARTISTS 667" with the Filter field at the right.</summary>
public sealed record ArtistsHeaderRow(ArtistsPageViewModel Page);

/// <summary>Up to <paramref name="Columns"/> artists side by side, each a circle, the name and two genres;
/// the columns share the width by layout, so a resize
/// that keeps the column count needs no new rows.</summary>
public sealed record ArtistTripleRow(IReadOnlyList<ArtistCell> Cells, double Gap, int Columns);

public sealed record NoMatchRow(string Text);

public sealed class ArtistsPageViewModel : LibraryPage
{
    private const double RecentCircle = 92;
    private const double ColumnGap = 16;

    private readonly RowList _rows = new();
    private readonly List<ArtistItem> _artists = [];
    private IReadOnlyList<ArtistItem> _recent = [];
    private readonly Shelf<ArtistItem, ArtistCell> _shelf;
    private ArtistShelfRow? _shelfRow;
    private ArtistsHeaderRow? _header;
    private string _filter = "";
    private bool _loaded;
    /// <summary>Only the beginning is there. <see cref="_total"/> is how many the whole list has.</summary>
    private bool _isStart;
    private uint? _total;

    public override bool IsLoadingFirst => !_loaded && !HasFailure;
    private int _columns = 3;
    private int _shelfColumns;
    private readonly RowMetrics _shelfSpacing = new();
    private IReadOnlyList<ArtistItem>? _shelfSource;

    public ArtistsPageViewModel(AppServices services) : base(services)
    {
        _shelf = new Shelf<ArtistItem, ArtistCell>(a => new ArtistCell(a, RecentCircle));
        _ = LoadAsync();
    }

    public override string Title => "Artists";
    public RowList Rows => _rows;

    public string Filter
    {
        get => _filter;
        set
        {
            if (!Set(ref _filter, value)) return;
            RebuildList();
        }
    }

    /// <summary>Empty while the rest may hold more of what the filter lets through.</summary>
    public string CountText => (_filter.Trim().Length > 0, _isStart) switch
    {
        (true, true) => "",
        (true, false) => Number(ShownCount),
        (false, true) => _total is { } total ? Number((int)total) : "",
        (false, false) => Number(_artists.Count),
    };
    private static string Number(int count) => count.ToString("N0", CultureInfo.InvariantCulture);
    private int ShownCount => Matches().Count();
    public bool IsEmptyShown => _loaded && _artists.Count == 0 && !HasFailure;

    protected override bool HasContent => _loaded;

    protected override void OnSizeChanged()
    {
        var listColumns = Math.Max(1, Math.Min(3, (int)((ContentWidth + ColumnGap) / (250 + ColumnGap))));
        var item = RecentCircle + 16;
        var columns = Math.Max(1, (int)((ContentWidth + 4) / (item + 4)));
        var gap = columns > 1 ? (ContentWidth - columns * item) / (columns - 1) : 0;
        // A new column count or a new list pages the shelf again; the shelf redraws itself (its Visible changes).
        if (columns != _shelfColumns || !ReferenceEquals(_shelfSource, _recent)) _shelf.Set(_recent, columns);
        _shelfColumns = columns;
        _shelfSource = _recent;
        _shelfSpacing.Set(item, Math.Max(0, gap));
        _shelfRow ??= new ArtistShelfRow(_shelf, item, _shelfSpacing);
        // The list rows lay their columns out by themselves and Recently played takes its spacing from _shelfSpacing:
        // only a new column count builds the rows again (resizing stays smooth).
        if (listColumns == _columns && _rows.Count > 0) return;
        _columns = listColumns;
        Rebuild();
    }

    protected override async Task ReadAsync(bool quiet, CancellationToken token)
    {
        var played = ReadRecent();
        if (!_loaded)
        {
            var start = await Services.Core.ArtistsStart();
            var first = await played;
            if (token.IsCancellationRequested) return;
            _isStart = true;
            _total = start.Total;
            Show(start.Artists, first);
        }
        Artist[] artists;
        try
        {
            artists = await Services.Core.Artists();
        }
        catch (ReadException) when (_isStart && !token.IsCancellationRequested)
        {
            RetrySoon();
            return;
        }
        var recent = await played;
        if (token.IsCancellationRequested) return;
        var wasStart = _isStart;
        _isStart = false;
        Show(artists, recent);
        if (!wasStart) return;
        // The rows may be the same, but now the count is known, and that nothing matches the filter.
        if (Matches().Any()) Raise(nameof(CountText));
        else RebuildList();
    }

    /// <summary>Whose albums were played last; what it shows when Segno does not answer.</summary>
    private async Task<IReadOnlyList<ArtistItem>> ReadRecent()
    {
        try
        {
            return (await Services.Core.RecentArtists(24)).Select(artist => new ArtistItem(Services, artist)).ToList();
        }
        catch (ReadException)
        {
            return _recent;
        }
    }

    private void Show(IEnumerable<Artist> read, IReadOnlyList<ArtistItem> recent)
    {
        var artists = read.Select(artist => new ArtistItem(Services, artist)).ToList();
        Failure = null;
        var sameArtists = Same(artists, _artists);
        var sameRecent = Same(recent, _recent);
        if (_loaded && sameArtists && sameRecent) return;
        if (!sameArtists)
        {
            _artists.Clear();
            _artists.AddRange(artists);
        }
        if (!sameRecent) _recent = recent;
        _loaded = true;
        Raise(nameof(IsLoadingFirst));
        Raise(nameof(CountText));
        Raise(nameof(IsEmptyShown));
        if (_rows.Count == 0) _columns = 0;
        // Pages Recently played when it changed; builds the rows when there are none.
        OnSizeChanged();
        Rebuild(reread: true);
    }

    private static bool Same(IReadOnlyList<ArtistItem> one, IReadOnlyList<ArtistItem> other) =>
        one.Select(artist => artist.Key).SequenceEqual(other.Select(artist => artist.Key));

    /// <summary><paramref name="reread"/>: only rows that differ are replaced; a new column count builds all.</summary>
    private void Rebuild(bool reread = false)
    {
        if (!_loaded || ContentWidth <= 0) return;
        _header ??= new ArtistsHeaderRow(this);
        var rows = new List<object>();
        if (_shelfRow is { } shelf && _recent.Count > 0 && _filter.Trim().Length == 0) rows.Add(shelf);
        rows.Add(_header);
        rows.AddRange(ListRows());
        if (!reread)
        {
            _rows.ReplaceAll(rows);
            return;
        }
        _rows.Merge(rows, row => row switch
        {
            ArtistShelfRow => "shelf",
            ArtistsHeaderRow => "header",
            ArtistTripleRow triple => $"{triple.Columns}\t" + string.Join('\n', triple.Cells.Select(cell => cell.Item.Key)),
            _ => row.ToString()!,
        });
    }

    /// <summary>A filter keystroke changes the list below the header only, so the field keeps its focus.</summary>
    private void RebuildList()
    {
        Raise(nameof(CountText));
        if (!_loaded) return;
        var headerIndex = _rows.IndexOf(_header!);
        var hasShelf = _recent.Count > 0 && _filter.Trim().Length == 0;
        if (headerIndex < 0 || (headerIndex == 1) != hasShelf)
        {
            Rebuild();
            return;
        }
        while (_rows.Count > headerIndex + 1) _rows.RemoveAt(_rows.Count - 1);
        foreach (var row in ListRows()) _rows.Add(row);
    }

    private IEnumerable<object> ListRows()
    {
        var shown = Matches().ToList();
        if (shown.Count == 0)
        {
            // The rest may still have one.
            if (_isStart) yield break;
            yield return new NoMatchRow($"No results for “{_filter.Trim()}”");
            yield break;
        }
        string? letter = null;
        var pending = new List<ArtistCell>();
        foreach (var artist in shown)
        {
            var l = string.IsNullOrEmpty(artist.Artist.Letter) ? "#" : artist.Artist.Letter;
            if (l != letter)
            {
                if (pending.Count > 0) { yield return new ArtistTripleRow(pending, ColumnGap, _columns); pending = []; }
                yield return new HeadingRow(l, IsLetter: true);
                letter = l;
            }
            pending.Add(new ArtistCell(artist, double.NaN));
            if (pending.Count == _columns) { yield return new ArtistTripleRow(pending, ColumnGap, _columns); pending = []; }
        }
        if (pending.Count > 0) yield return new ArtistTripleRow(pending, ColumnGap, _columns);
    }

    private IEnumerable<ArtistItem> Matches()
    {
        var needle = Fold(_filter.Trim());
        if (needle.Length == 0) return _artists;
        return _artists.Where(a => Fold(a.Name).Contains(needle));
    }

    /// <summary>Lower case without accents; the letters that do not decompose are mapped too.</summary>
    public static string Fold(string text)
    {
        var builder = new StringBuilder();
        foreach (var c in text.ToLowerInvariant().Normalize(NormalizationForm.FormD))
        {
            if (CharUnicodeInfo.GetUnicodeCategory(c) == UnicodeCategory.NonSpacingMark) continue;
            builder.Append(c switch { 'ø' => "o", 'æ' => "ae", 'œ' => "oe", 'ł' => "l", 'đ' => "d", 'ð' => "d", 'þ' => "th", 'ß' => "ss", 'ı' => "i", _ => c.ToString() });
        }
        return builder.ToString();
    }
}
