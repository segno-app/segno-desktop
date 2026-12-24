using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;

namespace Segno.WinUI.Pages;

/// <summary>
/// Home: Recently played as a 236 cover with the heading beside it and two rows of covers whose
/// bottom lines up with it; New in library as cards; Best new as two rows of covers. Playlists last.
/// Every shelf ends exactly at the window's right edge, so the arrows never hang beside a gap (<see cref="ShelfFit"/>).
/// Covers are about 90, 148 and 104 with fixed gaps of 14, 24 and 18.
/// </summary>
public sealed class HomePageViewModel : LibraryPage
{
    /// <summary>The hero's size at the target wall: heading 28 + 14 + two rows of 90 with 14 between.</summary>
    public const double HeroSize = 236;
    private const double WallHeading = 28 + 14;
    public const double HeroGap = 24;
    public const double WallTile = 90;
    public const double WallGap = 14;
    public const double CardSize = 148;
    public const double CardGap = 24;
    public const double BestTile = 104;
    public const double BestGap = 18;
    private const double PlaylistTile = 330;
    public const double PlaylistGap = 24;

    private IReadOnlyList<AlbumItem> _recent = [];
    private IReadOnlyList<AlbumItem> _wallItems = [];
    private IReadOnlyList<AlbumItem> _new = [];
    private IReadOnlyList<AlbumItem> _highlights = [];
    private IReadOnlyList<PlaylistItem> _playlists = [];
    private int _wallColumns;
    private int _cardColumns;
    private int _bestColumns;
    private int _playlistColumns;
    private double _wallSize = WallTile;
    private double _cardSize = CardSize;
    private double _bestSize = BestTile;
    private double _heroSize = HeroSize;
    private double _wallSpacing = WallGap;
    private double _bestSpacing = BestGap;
    private double _shelfWidth;
    private bool _loaded;

    public override bool IsLoadingFirst => !_loaded && !HasFailure;
    protected override bool HasContent => _loaded;

    public HomePageViewModel(AppServices services) : base(services)
    {
        Wall = new Shelf<AlbumItem, AlbumTile>(item => new AlbumTile(item, WallTile));
        NewShelf = new Shelf<AlbumItem, AlbumTile>(item => new AlbumTile(item, CardSize));
        BestShelf = new Shelf<AlbumItem, AlbumTile>(item => new AlbumTile(item, BestTile));
        PlaylistShelf = new Shelf<PlaylistItem, PlaylistItem>(item => item);
        Wall.PropertyChanged += (_, e) => { if (e.PropertyName == nameof(Wall.Visible)) FetchAhead(Wall); };
        NewShelf.PropertyChanged += (_, e) => { if (e.PropertyName == nameof(NewShelf.Visible)) FetchAhead(NewShelf); };
        BestShelf.PropertyChanged += (_, e) => { if (e.PropertyName == nameof(BestShelf.Visible)) FetchAhead(BestShelf); };
        _ = LoadAsync();
    }

    public override string Title => "Home";

    public Shelf<AlbumItem, AlbumTile> Wall { get; }
    public Shelf<AlbumItem, AlbumTile> NewShelf { get; }
    public Shelf<AlbumItem, AlbumTile> BestShelf { get; }
    public Shelf<PlaylistItem, PlaylistItem> PlaylistShelf { get; }

    /// <summary>The newest Recently Played album that is not playing, chosen together with the wall, which shows the
    /// others.</summary>
    public AlbumItem? Hero { get; private set; }

    public bool HasHero => Hero is not null;
    public int WallColumns => Math.Max(1, _wallColumns);
    public int BestColumns => Math.Max(1, _bestColumns);

    /// <summary>The covers' sizes now.</summary>
    public double WallSize => _wallSize;
    public double CardSizeNow => _cardSize;
    public double CardSpacing => _cardSpacing;
    private double _cardSpacing = CardGap;
    public double BestSize => _bestSize;

    /// <summary>The hero grows with the wall, so its top meets the heading and its bottom the wall's second row.</summary>
    public double HeroSizeNow => _heroSize;

    /// <summary>The space between covers.</summary>
    public double WallSpacing => _wallSpacing;
    public double BestSpacing => _bestSpacing;

    /// <summary>The shelves' width as laid out (the page's content width without its padding).</summary>
    public double ShelfWidth
    {
        get => _shelfWidth;
        set
        {
            if (Math.Abs(value - _shelfWidth) < 0.5) return;
            _shelfWidth = value;
            OnSizeChanged();
        }
    }

    /// <summary>The first read is on its way, or its albums are not on screen yet: empty tiles stand in this shelf's
    /// place.</summary>
    public bool WallWaits => _filled < 1 && !HasFailure;
    public bool NewWaits => _filled < 2 && !HasFailure;
    public bool BestWaits => _filled < 3 && !HasFailure;
    public override bool HasPlaceholders => true;

    /// <summary>With one album there is only its large cover: no shelf beside it, and no line for its name.</summary>
    public bool ShowBeside => WallWaits || Wall.HasItems;

    /// <summary>So then it has a tooltip.</summary>
    public string? HeroTip => ShowBeside || Hero is null ? null : $"{Hero.Name}\n{Hero.Subtitle}";

    public bool ShowWall => WallWaits || Wall.HasItems || HasHero;
    public bool ShowNew => NewWaits || NewShelf.HasItems;
    public bool ShowBest => BestWaits || BestShelf.HasItems;
    public bool ShowPlaylists => PlaylistShelf.HasItems;
    public int CardColumns => Math.Max(1, _cardColumns);
    public int PlaylistColumns => Math.Max(1, _playlistColumns);
    public double PlaylistWidth => Math.Max(1, Math.Floor((_shelfWidth - (PlaylistColumns - 1) * PlaylistGap) / PlaylistColumns));

    /// <summary>How many shelves have their albums, from the top.</summary>
    private int _filled;
    public bool IsEmptyShown => _loaded && !ShowWall && !ShowNew && !ShowBest && !ShowPlaylists && !HasFailure;

    protected override void OnSizeChanged()
    {
        var content = _shelfWidth > 0 ? _shelfWidth : ContentWidth;
        if (content <= 0) return;
        var (wall, wallSize, wallSpacing, hero) = ShelfFit.BesideLarge(content, HeroGap, WallHeading, WallTile, WallGap);
        var (cards, cardSize, cardSpacing) = ShelfFit.Row(content, CardSize, CardGap);
        var (best, bestSize, bestSpacing) = ShelfFit.Row(content, BestTile, BestGap);
        var playlists = Math.Clamp((int)((content + PlaylistGap) / (PlaylistTile + PlaylistGap)), 1, 3);
        if (wallSize != _wallSize || cardSize != _cardSize || bestSize != _bestSize || hero != _heroSize
            || cardSpacing != _cardSpacing || wallSpacing != _wallSpacing || bestSpacing != _bestSpacing)
        {
            _wallSize = wallSize;
            _cardSize = cardSize;
            _bestSize = bestSize;
            _heroSize = hero;
            _wallSpacing = wallSpacing;
            _cardSpacing = cardSpacing;
            _bestSpacing = bestSpacing;
            Raise(nameof(WallSize));
        }
        if (wall == _wallColumns && cards == _cardColumns && best == _bestColumns && playlists == _playlistColumns) return;
        _wallColumns = wall;
        _cardColumns = cards;
        _bestColumns = best;
        _playlistColumns = playlists;
        FillShelves();
        Raise(nameof(WallColumns));
        Raise(nameof(BestColumns));
        RaiseShown();
    }

    private void FillShelves()
    {
        if (_wallColumns == 0) return;
        if (_filled >= 1) Wall.Set(_wallItems, _wallColumns * 2);
        if (_filled >= 2) NewShelf.Set(_new, _cardColumns);
        if (_filled < 3) return;
        BestShelf.Set(_highlights, _bestColumns * 2);
        PlaylistShelf.Set(_playlists, PlaylistColumns == 1 ? 4 : PlaylistColumns * 3);
    }

    /// <summary>The covers of a shelf's next page, small: they are at hand for the arrow and for the columns a wider window
    /// adds.</summary>
    private async void FetchAhead(Shelf<AlbumItem, AlbumTile> shelf)
    {
        try
        {
            // What is on screen first.
            do await Task.Delay(300);
            while (StartCurtain.IsDown || Controls.CoverImage.Waiting > 0);
            foreach (var id in shelf.Upcoming.Select(item => item.CoverId).OfType<string>().ToList())
                if (Services.Covers.AnyReady(id, 1).Source is null && await Services.Covers.LoadAsync(id, Controls.CoverImage.Small) is { } cover)
                    await cover.SourceAsync();
        }
        catch (Exception error)
        {
            UnhandledErrors.Caught(error, "covers ahead");
        }
    }

    /// <summary>
    /// The shelves show by what they hold, and they are filled only once the page has a size: a load that ends before
    /// the first layout (a fast server) shows its shelves with that layout.
    /// </summary>
    private void RaiseShown()
    {
        foreach (var name in new[] { nameof(Hero), nameof(HasHero), nameof(ShowBeside), nameof(HeroTip), nameof(ShowWall), nameof(ShowNew), nameof(ShowBest), nameof(ShowPlaylists), nameof(IsEmptyShown),
            nameof(WallWaits), nameof(NewWaits), nameof(BestWaits) })
            Raise(name);
    }

    // ---- Loading: each list on its own, so one that Segno cannot answer does not empty the others ----

    /// <summary>Reads the shelves. <paramref name="quiet"/> (a live refresh): a failure keeps what is shown, and a
    /// shelf whose albums and marks are the same stays as it is, so nothing on screen redraws or moves.</summary>
    protected override async Task LoadAsync(bool quiet = false)
    {
        var token = BeginLoad();
        // A first read, or one after a failure, is no quiet refresh, also when a push asked for it.
        quiet &= _loaded && !HasFailure;
        if (!quiet) Failure = null;

        var recent = Try(() => Services.Core.FirstAlbums(AlbumOrder.Played, 40));
        var added = Try(() => Services.Core.FirstAlbums(AlbumOrder.Added, 24));
        var best = Try(() => Services.Core.FirstAlbums(AlbumOrder.BestNew, 32));
        var playlists = Try(() => Services.Core.Playlists());
        await Task.WhenAll(recent, added, best, playlists);
        StartupTiming.Mark("lists");
        // The window first, with its empty tiles, when it is on screen already.
        if (_filled < 3 && !StartCurtain.IsDown) await FirstFrame.Passed();
        if (token.IsCancellationRequested) return;

        var changed = !quiet;
        if (recent.Result.Items is { } r && (!quiet || Key(r) != _recentKey))
        {
            changed = true;
            _recent = r.Select(a => new AlbumItem(Services, a)).ToList();
            _recentKey = Key(r);
            Hero = _recent.FirstOrDefault(a => !a.IsPlaying);
            _wallItems = _recent.Where(a => !a.IsPlaying && a != Hero).ToList();
        }
        if (added.Result.Items is { } n && (!quiet || Key(n) != _newKey))
        {
            changed = true;
            _new = n.Select(a => new AlbumItem(Services, a)).ToList();
            _newKey = Key(n);
        }
        if (best.Result.Items is { } b && (!quiet || Key(b) != _bestKey))
        {
            changed = true;
            _highlights = b.Select(a => new AlbumItem(Services, a)).ToList();
            _bestKey = Key(b);
        }
        if (playlists.Result.Items is { } p)
        {
            var items = p.Select(playlist => new PlaylistItem(Services, playlist)).ToList();
            var key = string.Join('\n', items.Select(item => item.Key));
            if (!quiet || key != _playlistKey)
            {
                changed = true;
                _playlists = items;
                _playlistKey = key;
            }
        }
        if ((recent.Result.Error ?? added.Result.Error ?? best.Result.Error ?? playlists.Result.Error) is { } error) Failed(error, say: !quiet);
        if (!changed) return;
        _loaded = true;
        Raise(nameof(IsLoadingFirst));

        // A shelf at a time, each on screen before the next is made: all at once would hold the window up.
        while (_filled < 3 && !HasFailure)
        {
            _filled++;
            FillShelves();
            RaiseShown();
            if (_filled < 3 && !StartCurtain.IsDown) await UiPause.NextFrame();
            if (token.IsCancellationRequested) return;
        }
        _filled = 3;
        FillShelves();
        RaiseShown();
        StartCurtain.PageIsReady("home");
    }

    private string _recentKey = "", _newKey = "", _bestKey = "", _playlistKey = "";

    /// <summary>What a shelf shows of its albums: which, in which order, their badge, pie and playing mark.</summary>
    private string Key(IReadOnlyList<Album> albums) => string.Join("\n", albums.Select(album =>
    {
        var item = new AlbumItem(Services, album);
        return $"{album.Id}\t{album.Name}\t{item.HasRating}\t{item.RatingText}\t{item.ShowsRing}\t{Math.Round(item.HeardPart, 2)}\t{item.IsPlaying}";
    }));

    private static async Task<(T[]? Items, ReadException? Error)> Try<T>(Func<Task<T[]>> read)
    {
        try
        {
            return (await read(), null);
        }
        catch (ReadException error)
        {
            return (null, error);
        }
    }
}
