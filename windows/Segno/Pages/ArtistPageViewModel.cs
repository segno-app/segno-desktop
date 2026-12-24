using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Pages;

/// <summary>"Albums 9" over a section of the discography, "Releases 14" over all of it; the first one carries the order toggle.</summary>
public sealed record ArtistSectionRow(ArtistPageViewModel Page, string Title, int Count, bool Sortable);

/// <summary>One release of the discography: year, 64 cover with its marks, title, runtime (and the album's artist on Appears On).
/// <paramref name="Kind"/> is said after the runtime where no heading says it.</summary>
public sealed record ArtistAlbumRow(ArtistPageViewModel Page, AlbumItem Item, bool AppearsOn, string? Kind)
{
    public string Year => Item.Album.ReleaseYear is { } year and > 0 ? year.ToString() : "";

    public string Line
    {
        get
        {
            string?[] parts = [AppearsOn ? Item.ArtistName : null, Formatting.Collection(Item.Album.DurationMs), Kind];
            return string.Join(" · ", parts.Where(part => !string.IsNullOrEmpty(part)));
        }
    }
}

public sealed class ArtistPageViewModel : LibraryPage
{
    /// <summary>One part of the discography: the releases of one kind, in Segno's order (oldest first).</summary>
    public sealed record Section(string Title, IReadOnlyList<Album> Albums, bool AppearsOn);

    /// <summary>
    /// The photo uses the Album page's picture rule (<see cref="DetailPicture"/>), so for the same window the photo and the
    /// album cover are the same size in the same place and the flight between the two pages does not jump.
    /// </summary>
    private const double ColumnGap = DetailPicture.ColumnGap;

    private readonly RowList _rows = new();
    private readonly string _id;
    private string _name;
    private Artist? _artist;
    private const string OrderKey = "artist.order";
    private bool _newestFirst = LocalSettings.Get(OrderKey) == "newest";
    private IReadOnlyList<Section> _sections = [];
    private double _photo = DetailPicture.Last;
    private double _titleSize = 40;

    public ArtistPageViewModel(AppServices services, string id, string? name, string? coverId = null, Palette? accent = null) : base(services)
    {
        _id = id;
        (_name, _knownCover) = (name ?? "", coverId);
        // The list it was opened from has the artist's colours already; for the rest the core knows or asks by the cover.
        Show(coverId is null ? new Showing.Loading() : new Showing.Own(new Cover(coverId, false), accent));
        services.Music.Changed += OnPlaybackChanged;
        services.Shell.PropertyChanged += OnShellChanged;
        PlayPrimary = new RelayCommand(() =>
        {
            if (IsLive) Services.Music.PlayOrPause();
            else Services.Actions.PlayArtist(_id);
        });
        PlayNewest = new RelayCommand(() => Services.Actions.PlayArtist(_id, ArtistOrder.Newest));
        PlayBest = new RelayCommand(() => Services.Actions.PlayArtist(_id, ArtistOrder.Best));
        Shuffle = new RelayCommand(() => Services.Actions.PlayArtist(_id, shuffle: true));
        PlayNext = new RelayCommand(() => Services.Actions.PlayNext(new Source.OfArtist(_id)));
        AddToQueue = new RelayCommand(() => Services.Actions.AddToQueue(new Source.OfArtist(_id)));
        ToggleOrder = new RelayCommand(() =>
        {
            _newestFirst = !_newestFirst;
            LocalSettings.Set(OrderKey, _newestFirst ? "newest" : "oldest");
            Raise(nameof(OrderLabel));
            Rebuild();
        });
        Rebuild();
        _ = LoadAsync();
    }

    public override string Title => _name;
    public RowList Rows => _rows;
    public string Name => _name;

    /// <summary>All the artist's albums, dragged by the photo.</summary>
    public Segno.WinUI.Services.AppDrag Drag() => Segno.WinUI.Services.AppDrag.ForArtist(_id, _name, CoverId);
    /// <summary>What whoever opened the page has shown, until the artist is read.</summary>
    private readonly string? _knownCover;
    public string? CoverId => _artist is null ? _knownCover : _artist.CoverId;
    public bool HasMultipleReleases => _artist is { ReleaseCount: > 1 };
    public double PhotoSize => _photo;
    public double TitleSize => _titleSize;

    /// <summary>The Details block under the photo: Genres, Songs, Plays, Rating.</summary>
    public IReadOnlyList<FactRow> Facts { get; private set; } = [];

    public IReadOnlyList<Section> Sections => _sections;

    /// <summary>The order toggle's words: Segno's order is oldest first; newest first is its reverse.</summary>
    public string OrderLabel => _newestFirst ? "Newest first" : "Oldest first";

    public RelayCommand PlayPrimary { get; }
    public RelayCommand PlayNewest { get; }
    public RelayCommand PlayBest { get; }
    public RelayCommand Shuffle { get; }
    public RelayCommand PlayNext { get; }
    public RelayCommand AddToQueue { get; }
    public RelayCommand ToggleOrder { get; }

    public string ArtistId => _id;

    private bool IsLive => Services.Music.Now?.ArtistId == _id;

    /// <summary>Pause / Resume while one of the artist's albums is the live queue's current one.</summary>
    public string PlayLabel => IsLive ? Services.Music.Plays ? "Pause" : "Resume" : "Play";

    /// <summary>All that <see cref="PlayLabel"/> can be.</summary>
    public string[] PlayWords { get; } = ["Play", "Pause", "Resume"];

    public string PlayGlyph => PlayLabel == "Pause" ? Glyph.Pause : Glyph.Play;

    private void OnPlaybackChanged()
    {
        Raise(nameof(PlayLabel));
        Raise(nameof(PlayGlyph));
    }

    protected override void OnSizeChanged()
    {
        var page = PageWidth - LeftMargin - RightMargin;
        var photo = DetailPicture.Size(page, PageHeight);
        if (photo != _photo)
        {
            _photo = photo;
            Raise(nameof(PhotoSize));
        }
        FitTitle();
    }

    private void FitTitle()
    {
        var right = Math.Max(200, PageWidth - LeftMargin - RightMargin - _photo - ColumnGap);
        var size = TitleFit.Size(_name, right - 12, 44, 28);
        if (size == _titleSize) return;
        _titleSize = size;
        Raise(nameof(TitleSize));
    }

    protected override bool HasContent => _artist is not null;

    public override void Detach()
    {
        base.Detach();
        Services.Music.Changed -= OnPlaybackChanged;
        Services.Shell.PropertyChanged -= OnShellChanged;
    }

    private void OnShellChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(ShellViewModel.GroupsByType)) Rebuild();
    }

    protected override async Task ReadAsync(bool quiet, CancellationToken token)
    {
        var page = await Services.Core.Artist(_id);
        if (token.IsCancellationRequested) return;
        _artist = page.Artist;
        Failure = null;
        _name = _artist.Name;
        _sections = BuildSections(page);
        Facts = BuildFacts(_artist);
        // The artist's own accent for the whole window; the backdrop takes the artist's picture.
        Show(new Showing.Own(_artist.Cover, _artist.Accent));
        foreach (var name in new[] { nameof(Title), nameof(Name), nameof(CoverId), nameof(HasMultipleReleases), nameof(Sections), nameof(Facts) })
        {
            Raise(name);
        }
        if (PageWidth > 0) FitTitle();
        Rebuild();
    }

    protected override void OnFailed()
    {
        if (_artist is null) Show(new Showing.Playing());
    }

    /// <summary>One list, no tabs: each section's heading, then its rows, Appears On last. Without groups all of it by year.</summary>
    private void Rebuild()
    {
        var rows = new List<object>();
        var first = true;
        if (!Services.Shell.GroupsByType && _sections.Count > 0)
        {
            var all = _sections.SelectMany(section => section.Albums).OrderBy(album => album.ReleaseYear ?? 0).ToList();
            if (_newestFirst) all.Reverse();
            rows.Add(new ArtistSectionRow(this, "Releases", all.Count, HasMultipleReleases));
            foreach (var album in all)
                rows.Add(new ArtistAlbumRow(this, new AlbumItem(Services, album), album.Section == Segno.Client.Section.AppearsOn, KindOf(album)));
        }
        else foreach (var section in _sections)
        {
            rows.Add(new ArtistSectionRow(this, section.Title, section.Albums.Count, first && !section.AppearsOn && HasMultipleReleases));
            first = false;
            var albums = _newestFirst ? section.Albums.Reverse() : section.Albums;
            foreach (var album in albums) rows.Add(new ArtistAlbumRow(this, new AlbumItem(Services, album), section.AppearsOn, null));
        }
        _rows.Merge(rows, row => row switch
        {
            ArtistSectionRow section => $"section\t{section.Title}\t{section.Count}\t{section.Sortable}",
            ArtistAlbumRow album => $"album\t{album.AppearsOn}\t{album.Kind}\t{album.Item.Key}",
            _ => row.ToString()!,
        });
    }

    private static IReadOnlyList<FactRow> BuildFacts(Artist artist)
    {
        var facts = new List<FactRow>();
        if (artist.Genres.Length > 0) facts.Add(FactRow.OfGenres(artist.Genres));
        if (artist.SongCount is var songs and > 0) facts.Add(new FactRow("Songs", songs.ToString("N0")));
        if (artist.PlayCount is var plays and > 0) facts.Add(new FactRow("Plays", plays.ToString("N0")));
        if (artist.MeanRating is { } rating and > 0)
            facts.Add(new FactRow("Rating", "★ " + rating.ToString("0.0", System.Globalization.CultureInfo.InvariantCulture)));
        return facts;
    }

    /// <summary>The parts of the discography as the core sorted them.</summary>
    private static IReadOnlyList<Section> BuildSections(ArtistPage page) => page.Albums
        .GroupBy(album => album.Section)
        .OrderBy(part => part.Key)
        .Select(part => new Section(TitleOf(part.Key), part.ToList(), part.Key == Segno.Client.Section.AppearsOn))
        .ToList();

    /// <summary>The album page's shelf (Previous / Next Album): the artist's own releases in the order of this page's
    /// sections, oldest first; Appears On is not the artist's.</summary>
    internal static IReadOnlyList<Album> Shelf(ArtistPage page) =>
        BuildSections(page).Where(part => !part.AppearsOn).SelectMany(part => part.Albums).ToList();

    private static string? KindOf(Album album) => album.Section switch
    {
        Segno.Client.Section.Albums => null,
        Segno.Client.Section.Eps => "EP",
        Segno.Client.Section.Singles => "Single",
        Segno.Client.Section.Live => "Live",
        Segno.Client.Section.Compilations => "Compilation",
        Segno.Client.Section.Soundtracks => "Soundtrack",
        Segno.Client.Section.Remixes => "Remix",
        Segno.Client.Section.Demos => "Demo",
        Segno.Client.Section.Bootlegs => "Bootleg",
        Segno.Client.Section.Interviews => "Interview",
        _ => "Appears on",
    };

    private static string TitleOf(Segno.Client.Section section) => section switch
    {
        Segno.Client.Section.Albums => "Albums",
        Segno.Client.Section.Eps => "EPs",
        Segno.Client.Section.Singles => "Singles",
        Segno.Client.Section.Live => "Live",
        Segno.Client.Section.Compilations => "Compilations",
        Segno.Client.Section.Soundtracks => "Soundtracks",
        Segno.Client.Section.Remixes => "Remixes",
        Segno.Client.Section.Demos => "Demos",
        Segno.Client.Section.Bootlegs => "Bootlegs",
        Segno.Client.Section.Interviews => "Interviews",
        _ => "Appears on",
    };
}
