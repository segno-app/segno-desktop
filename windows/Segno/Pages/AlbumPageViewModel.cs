using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using DispatcherTimer = Segno.WinUI.Threading.DispatcherTimer;

namespace Segno.WinUI.Pages;

public sealed record DiscRow(string Title, string Length, string AlbumId, int Number, string? CoverId);

/// <summary>A song of the album; <see cref="Stopped"/> replaces the length with "0:58 of 3:22" on the unfinished song.</summary>
public sealed class AlbumSongRow(SongItem item, string? stopped)
{
    public SongItem Item => item;
    public string? Stopped { get; private set; } = stopped;
    public string LengthText => Stopped ?? Item.Length;

    /// <summary>The resume point moved: the row on screen redraws its length, and stays the same row.</summary>
    public event Action? Changed;

    public void Stop(string? text)
    {
        if (text == Stopped) return;
        Stopped = text;
        Changed?.Invoke();
    }
}

public sealed class AlbumPageViewModel : LibraryPage
{
    private readonly RowList _rows = new();
    private readonly string _id;
    private readonly string _name;
    /// <summary>Null until it is read, when only its name was known.</summary>
    private Album? _album;
    private AlbumPage? _page;
    private IReadOnlyList<Album> _shelf = [];
    /// <summary>The picture column: <see cref="DetailPicture"/>, the same rule as the Artist page.</summary>
    private double _cover = DetailPicture.Last;
    private const double ColumnGap = DetailPicture.ColumnGap;
    private double _titleSize = 40;

    public AlbumPageViewModel(AppServices services, string id, string? name, Album? album = null, string? coverId = null) : base(services)
    {
        (_id, _name, _album, _knownCover) = (id, name ?? "", album, coverId);
        services.Music.Changed += OnPlaybackChanged;
        services.Music.RatingChanged += OnRatingChanged;
        _minute.Tick += (_, _) => ShowFacts();
        ShowColour();
        ShowFacts();
        PlayPrimary = new RelayCommand(RunPrimary);
        PlayFromStart = new RelayCommand(() => Services.Actions.PlayAlbum(_id));
        PlayNext = new RelayCommand(() => Services.Actions.PlayNext(new Source.OfAlbum(_id)));
        AddToQueue = new RelayCommand(() => Services.Actions.AddToQueue(new Source.OfAlbum(_id)));
        ShowArtist = new RelayCommand(() => Services.OpenArtist(ArtistId!, ArtistName), () => ArtistId is not null);
        Shuffle = new RelayCommand(() => Services.Actions.Shuffle(_page?.Songs ?? [], AlbumTitle));
        Rebuild();
        _ = LoadAsync();
    }

    public override string Title => AlbumTitle;
    public RowList Rows => _rows;

    public string AlbumTitle => _album?.Name ?? _name;
    public string ArtistName => _album?.ArtistName ?? "";
    public string? ArtistId => _album?.ArtistId;
    /// <summary>What whoever opened the page has shown, until the album is read.</summary>
    private readonly string? _knownCover;
    public string? CoverId => _album is null ? _knownCover : _album.CoverId;
    public double CoverSize => _cover;
    public double TitleSize => _titleSize;

    /// <summary>The list column's width: page − margins − picture column − gap.</summary>
    public double RightWidth => Math.Max(200, PageWidth - LeftMargin - RightMargin - _cover - ColumnGap);

    public IReadOnlyList<FactRow> Facts { get; private set; } = [];

    /// <summary>"EP · 1987 · CD · Deluxe Edition · 10 songs · 38m": the kind when it is not an album.</summary>
    public string HeaderLine
    {
        get
        {
            if (_album is not { } album) return "";
            return Formatting.Facts(Formatting.SpecialReleaseKind(album.ReleaseTypes),
                Formatting.Year((int?)album.ReleaseYear), album.Media, album.EditionTitle, Formatting.Count(album.SongCount, "song", "songs"),
                Formatting.Collection(album.DurationMs));
        }
    }

    /// <summary>The stars; a click sets them.</summary>
    public int Rating
    {
        get => Services.Music.Rating(_id, _album?.UserRating ?? 0);
        set
        {
            var was = Rating;
            if (value != was && _album is not null) Services.Music.Rate(_id, value, was);
        }
    }

    private void OnRatingChanged(string? albumId)
    {
        if (albumId is null || albumId == _id) Raise(nameof(Rating));
    }

    // ---- The Play ▾ combo ----

    public RelayCommand PlayPrimary { get; }
    public RelayCommand PlayFromStart { get; }
    public RelayCommand PlayNext { get; }
    public RelayCommand AddToQueue { get; }
    public RelayCommand ShowArtist { get; }
    public RelayCommand Shuffle { get; }

    /// <summary>The whole album, dragged by its cover.</summary>
    public Segno.WinUI.Services.AppDrag Drag() => Segno.WinUI.Services.AppDrag.ForAlbum(_id, AlbumTitle, CoverId);

    private bool IsLiveAlbum => Services.Music.Now?.AlbumId == _id;
    private ResumePoint? Unfinished => !IsLiveAlbum && _album is { Progress: Progress.Unfinished, Resume: { } point } ? point : null;

    public string PlayLabel => IsLiveAlbum
        ? Services.Music.Plays ? "Pause" : "Resume"
        : Unfinished is { } point ? $"Resume song {point.Index + 1}" : "Play";

    /// <summary>All that <see cref="PlayLabel"/> can be for this album, with the last song for the number.</summary>
    public string[] PlayWords => ["Play", "Pause", "Resume", $"Resume song {Math.Max(1, _album?.SongCount ?? 0)}"];

    /// <summary>The glyph beside the label: pause while this album plays, else play.</summary>
    public string PlayGlyph => PlayLabel == "Pause" ? Glyph.Pause : Glyph.Play;

    public bool ShowsPlayFromStart => IsLiveAlbum || Unfinished is not null;

    /// <summary>Where an unfinished album was left: the kind of device that played it last, and when. The device is empty when
    /// Segno no longer knows it.</summary>
    private FactRow? StoppedFact()
    {
        if (Unfinished is not { } point) return null;
        var device = KnownDevice.Of(point.UpdatedBy, Services.Music.OwnDevice);
        var glyph = device?.Glyph ?? "";
        if (point.UpdatedAt.AsTime() is not { } at) return device?.Name is { } name ? new FactRow("Stopped", name) { Glyph = glyph } : null;
        var ago = Formatting.Ago(at, DateTimeOffset.Now);
        // "Now" alone would say that it plays.
        return new FactRow("Stopped", ago == "now" ? "Just now" : char.ToUpperInvariant(ago[0]) + ago[1..]) { Glyph = glyph, Device = device?.Name };
    }

    /// <summary>"5 minutes ago" does not stay true.</summary>
    private readonly DispatcherTimer _minute = new() { Interval = TimeSpan.FromMinutes(1) };

    /// <summary>The same rows stay when nothing in them has changed: playback tells of itself often.</summary>
    private void ShowFacts()
    {
        var about = BuildFacts(_album);
        IReadOnlyList<FactRow> facts = StoppedFact() is { } stopped ? [stopped, .. about] : about;
        if (facts.SequenceEqual(Facts)) return;
        Facts = facts;
        Raise(nameof(Facts));
    }

    protected override void OnShown()
    {
        base.OnShown();
        ShowFacts();
        _minute.Start();
    }

    protected override void OnLeft() => _minute.Stop();

    private void RunPrimary()
    {
        if (IsLiveAlbum) Services.Music.PlayOrPause();
        else if (Unfinished is { } point) Services.Actions.PlayAlbum(_id, (int)point.Index, (long)point.PositionMs);
        else Services.Actions.PlayAlbum(_id);
    }

    private void OnPlaybackChanged()
    {
        foreach (var row in _rows.OfType<AlbumSongRow>()) row.Stop(Stopped(row.Item));
        Raise(nameof(PlayLabel));
        Raise(nameof(PlayGlyph));
        Raise(nameof(ShowsPlayFromStart));
        ShowFacts();
    }

    // ---- Layout: the shared picture rule (DetailPicture) ----

    protected override void OnSizeChanged()
    {
        var page = PageWidth - LeftMargin - RightMargin;
        var cover = DetailPicture.Size(page, PageHeight);
        if (cover != _cover)
        {
            _cover = cover;
            Raise(nameof(CoverSize));
        }
        Raise(nameof(RightWidth));
        _titleSize = TitleFit.Size(AlbumTitle, RightWidth - 12);
        Raise(nameof(TitleSize));
    }

    // ---- Loading ----

    protected override bool HasContent => _page is not null;

    public override void Detach()
    {
        base.Detach();
        Services.Music.Changed -= OnPlaybackChanged;
        Services.Music.RatingChanged -= OnRatingChanged;
    }

    /// <summary>Previous Album / Next Album (Ctrl+PageUp / Ctrl+PageDown): the artist's album before or after this one
    /// on the artist page; null at either end or before the artist is read.</summary>
    public Album? PreviousAlbum => Neighbour(-1);

    public Album? NextAlbum => Neighbour(1);

    private Album? Neighbour(int step)
    {
        var index = _shelf.ToList().FindIndex(album => album.Id == _id);
        if (index < 0) return null;
        var neighbour = index + step;
        return neighbour >= 0 && neighbour < _shelf.Count ? _shelf[neighbour] : null;
    }

    private async Task LoadShelfAsync(CancellationToken token)
    {
        if (ArtistId is not { } artistId) return;
        try
        {
            var artist = await Services.Core.Artist(artistId);
            if (token.IsCancellationRequested) return;
            _shelf = ArtistPageViewModel.Shelf(artist);
            Raise(nameof(PreviousAlbum));
            Raise(nameof(NextAlbum));
        }
        catch (ReadException)
        {
            // No shelf: Previous and Next Album do nothing on this page.
        }
    }

    protected override async Task ReadAsync(bool quiet, CancellationToken token)
    {
        var page = await Services.Core.Album(_id);
        if (token.IsCancellationRequested) return;
        (_page, _album) = (page, page.Album);
        Failure = null;
        ShowFacts();
        ShowColour();
        Rebuild();
        RaiseAll();
        ShowArtist.RaiseCanExecuteChanged();
        OnSizeChanged();
        _ = LoadShelfAsync(token);
    }

    protected override void OnFailed()
    {
        if (_album is null) Show(new Showing.Playing());
    }

    private void RaiseAll()
    {
        foreach (var name in new[]
        {
            nameof(Title), nameof(AlbumTitle), nameof(ArtistName), nameof(ArtistId), nameof(CoverId),
            nameof(HeaderLine), nameof(Rating), nameof(PlayLabel), nameof(PlayGlyph), nameof(PlayWords),
            nameof(ShowsPlayFromStart),
        })
        {
            Raise(name);
        }
    }

    private void ShowColour() =>
        Show(_album is { } album ? new Showing.Own(album.Cover, album.Accent)
            : _knownCover is { } cover ? new Showing.Own(new Cover(cover, false), null) : new Showing.Loading());

    private void Rebuild()
    {
        var rows = new List<object>();
        if (_page is { } page)
        {
            var items = new List<SongItem>();
            uint? disc = null;
            foreach (var song in page.Songs)
            {
                var number = song.Disc ?? 1;
                if (page.Album.Discs.Length > 1 && number != disc)
                {
                    disc = number;
                    var about = page.Album.Discs.FirstOrDefault(one => one.Number == number);
                    rows.Add(new DiscRow(about?.Title is { Length: > 0 } title ? $"Disc {number} · {title}" : $"Disc {number}",
                        Formatting.Collection(about?.DurationMs ?? 0), _id, (int)number, CoverId));
                }
                var item = new SongItem(Services, song, played => Services.Actions.PlayAlbum(_id, played.Index));
                items.Add(item);
                rows.Add(new AlbumSongRow(item, Stopped(item)));
            }
            SongItem.Link(items);
        }
        // A read after a play, a moved resume point or a library change: rows that show the same stay, with their
        // selection and focus; only their "0:58 of 3:22" may change.
        _rows.Merge(rows, row => row is AlbumSongRow song ? song.Item.Key : row.ToString()!, (kept, fresh) =>
        {
            if (kept is AlbumSongRow old && fresh is AlbumSongRow now) old.Stop(now.Stopped);
        });
        SongItem.Link(_rows.OfType<AlbumSongRow>().Select(row => row.Item).ToList());
    }

    /// <summary>"0:58 of 3:22" on the song the album was left at, or where the live queue is paused in it.</summary>
    private string? Stopped(SongItem song) => IsLiveAlbum ? song.Stopped
        : Unfinished is { PositionMs: >= 1000 } point && point.SongId == song.Id
            ? Formatting.PlaceOfLength((long)point.PositionMs, (long)(point.SongDurationMs > 0 ? point.SongDurationMs : song.Song.DurationMs)) : null;

    private static IReadOnlyList<FactRow> BuildFacts(Album? album)
    {
        if (album is null) return [];
        var facts = new List<FactRow>();
        if (album.Genres.Length > 0) facts.Add(FactRow.OfGenres(album.Genres));
        if (album.EditionYear is { } edition && edition != album.ReleaseYear) facts.Add(new FactRow("Edition", edition.ToString()));
        if (album.CreatedAt.AsTime() is { } added) facts.Add(new FactRow("Added", Formatting.MonthYear(added)));
        if (!string.IsNullOrWhiteSpace(album.RecordLabel)) facts.Add(new FactRow("Label", album.RecordLabel!));
        if (!string.IsNullOrWhiteSpace(album.CatalogNumber)) facts.Add(new FactRow("Catalogue", album.CatalogNumber!));
        if (!string.IsNullOrWhiteSpace(album.AudioFormat)) facts.Add(new FactRow("Format", album.AudioFormat!));
        if (album.PlayCount is var plays and > 0)
        {
            var last = album.LastListenedAt.AsTime() is { } at ? $"last {Formatting.Relative(at, DateTimeOffset.Now)}" : null;
            facts.Add(new FactRow("Plays", Formatting.Facts(plays.ToString(), last)));
        }
        return facts;
    }
}

/// <summary>A label/value row of the facts block (72 label column in tertiary, values primary).</summary>
public sealed record FactRow(string Label, string Value)
{
    /// <summary>What the closed Details shows of this row: the first three genres.</summary>
    public string? Closed { get; private init; }

    /// <summary>Before the value: the kind of device, and its name for the tooltip.</summary>
    public string Glyph { get; init; } = "";
    public string? Device { get; init; }
    public bool HasGlyph => Glyph.Length > 0;

    /// <summary>"Stopped, 3 days ago, Work laptop", for the screen reader.</summary>
    public string Words => string.Join(", ", new[] { Label, Value, Device }.Where(word => !string.IsNullOrEmpty(word)));

    public static FactRow OfGenres(string[] genres) =>
        new("Genres", string.Join(", ", genres)) { Closed = string.Join(", ", genres.Take(3)) };
}
