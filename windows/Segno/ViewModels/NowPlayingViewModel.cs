using System.Collections.ObjectModel;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;

namespace Segno.WinUI.ViewModels;

/// <summary>
/// Now Playing: the player (big cover, title, credit, seek, transport; from <see cref="PlaybackViewModel"/>)
/// and the playing run: the album block around the current song, the playlist, or the single songs between two albums.
/// The album's stars are editable here and with keys 0–5.
/// </summary>
public sealed class NowPlayingViewModel : ViewModelBase
{
    private readonly AppServices _services;
    private IReadOnlyList<QueueEntry> _built = [];
    private int? _builtCurrent;
    private string _runTitle = "";
    private string _runFacts = "";
    private string _runPlace = "";
    private string? _runAlbumId;
    private IReadOnlyList<QueueEntry> _runBlock = [];
    private int _runStart;
    private readonly Dictionary<string, string?> _kinds = [];

    public NowPlayingViewModel(AppServices services, PlaybackViewModel playback)
    {
        _services = services;
        Playback = playback;
        ToggleShuffle = new RelayCommand(() => Music.Press(new Press.Shuffle(!IsShuffled)));
        CycleRepeat = new RelayCommand(() => Music.Press(new Press.Repeat(
            Repeat switch { Repeat.All => Repeat.One, Repeat.One => Repeat.Off, _ => Repeat.All })));
        OpenAlbum = new RelayCommand(() =>
        {
            if (Playback.AlbumId is not { } id) return;
            services.Shell.NowPlaying = false;
            services.OpenAlbum(id, Playback.AlbumName, Playback.CoverId);
        }, () => Playback.AlbumId is not null);
        OpenArtist = new RelayCommand(() =>
        {
            if (Playback.ArtistId is not { } id) return;
            services.Shell.NowPlaying = false;
            services.OpenArtist(id, Playback.Artist);
        });
        Music.RatingChanged += _ => Raise(nameof(Rating));
        Music.Changed += OnChanged;
        OnChanged();
    }

    private Music Music => _services.Music;

    public PlaybackViewModel Playback { get; }
    public ObservableCollection<QueueRow> Rows { get; } = [];

    /// <summary>The live queue's modes; Segno applies them.</summary>
    public bool IsShuffled => Music.Queue?.Shuffle == true;
    public Repeat Repeat => Music.Queue?.Repeat ?? Repeat.Off;
    public bool IsRepeating => Repeat != Repeat.Off;
    public string RepeatGlyph => Repeat == Repeat.One ? "\uE8ED" : "\uE8EE";
    public string RepeatTip => Repeat switch { Repeat.All => "Repeat the queue", Repeat.One => "Repeat this song", _ => "Repeat" };
    public RelayCommand ToggleShuffle { get; }
    public RelayCommand CycleRepeat { get; }

    public string RunTitle { get => _runTitle; private set => Set(ref _runTitle, value); }
    /// <summary>Under the heading: "Album · 2019 · 11 songs · 1h 1m", the album's release type first
    /// (EP, Live, Compilation…; left out until it is known).</summary>
    public string RunFacts { get => _runFacts; private set => Set(ref _runFacts, value); }
    public bool IsAlbumRun => _runAlbumId is not null;

    /// <summary>The playing album's stars.</summary>
    public int Rating
    {
        get => Playback.AlbumId is { } id ? Music.Rating(id, Playback.Entry?.AlbumRating ?? 0) : 0;
        set
        {
            var was = Rating;
            if (Playback.AlbumId is not { } id || value == was) return;
            Music.Rate(id, value, was);
        }
    }

    public RelayCommand OpenAlbum { get; }
    public RelayCommand OpenArtist { get; }

    /// <summary>Another song plays, or the playing one stands elsewhere in the queue; true when another album, playlist or
    /// group of single songs began with it.</summary>
    public event Action<bool>? SongMoved;

    /// <summary>Around every change of the rows.</summary>
    public event Action? RowsChanging;
    public event Action? RowsChanged;

    /// <summary>The list's; false when nothing was selected.</summary>
    public Func<bool>? ClearSelection { get; set; }

    private static readonly string[] ModeNames =
    [
        nameof(Rating), nameof(IsShuffled), nameof(Repeat), nameof(IsRepeating), nameof(RepeatGlyph), nameof(RepeatTip),
    ];

    private void OnChanged()
    {
        foreach (var name in ModeNames) Raise(name);
        // The album link is live as soon as the playing song has an album (a disabled link draws a plate).
        OpenAlbum.RaiseCanExecuteChanged();
        Rebuild();
    }

    private void Rebuild()
    {
        var queue = Music.Entries;
        var current = Music.StandsAt;
        if (ReferenceEquals(queue, _built) && current == _builtCurrent)
        {
            QueueColumnViewModel.MarkCurrent(Rows, Music);
            return;
        }
        var moved = current != _builtCurrent;
        var (run, songs) = ((_runAlbumId, RunTitle), _runBlock.Select(entry => entry.SongId).ToHashSet());
        _built = queue;
        _builtCurrent = current;
        var fresh = new List<QueueRow>();
        _runAlbumId = null;
        (_runStart, _runBlock) = (0, queue);
        if (current is not { } index || index >= queue.Count)
        {
            // Nothing plays.
        }
        else if (Music.Queue is { PlaylistId: not null, Name: { Length: > 0 } name })
        {
            RunTitle = name;
            RunFacts = Formatting.Facts("Playlist", Facts(queue, null));
            fresh.AddRange(queue.Select((entry, i) => new QueueSongRow(entry, i, false, null)));
        }
        else
        {
            var parts = QueueList.PartsOf(queue);
            var at = Array.FindIndex(parts, one => index < one.Start + one.Count);
            var part = parts[at];
            if (part.IsAlbum)
            {
                _runAlbumId = queue[index].AlbumId;
                _runStart = (int)part.Start;
                _runBlock = queue.Skip(_runStart).Take((int)part.Count).ToList();
                RunTitle = QueueList.ReadSong(_runBlock)?.AlbumName ?? "";
                RunFacts = FactsOfAlbum(KindOf(_runAlbumId!));
                fresh.AddRange(QueueList.Build(queue, [part]).Skip(1));
            }
            else
            {
                RunTitle = "";
                RunFacts = "";
                var (first, last) = (at, at);
                while (first > 0 && !parts[first - 1].IsAlbum) first--;
                while (last < parts.Length - 1 && !parts[last + 1].IsAlbum) last++;
                var loose = parts[first..(last + 1)];
                _runStart = (int)loose[0].Start;
                _runBlock = queue.Skip(_runStart).Take(loose.Sum(one => (int)one.Count)).ToList();
                fresh.AddRange(QueueList.Build(queue, loose));
            }
        }
        // Only what changed: a new version of the same queue keeps the rows, so the list does not jump.
        RowsChanging?.Invoke();
        QueueList.Merge(Rows, fresh);
        RowsChanged?.Invoke();
        BuildPlace(queue, current);
        QueueColumnViewModel.MarkCurrent(Rows, Music);
        foreach (var name in new[] { nameof(IsAlbumRun), nameof(Rating), nameof(RunHeading) }) Raise(name);
        if (moved) SongMoved?.Invoke(run != (_runAlbumId, RunTitle) || !_runBlock.Any(entry => songs.Contains(entry.SongId)));
    }

    /// <summary>"EP", "Live"… from Segno's release types; null for a plain album and while it loads. The first
    /// lookup reads the album and fills the word in when that album is still the playing run.</summary>
    private string? KindOf(string albumId)
    {
        if (_kinds.TryGetValue(albumId, out var known)) return known;
        _kinds[albumId] = null;
        _ = LoadKindAsync(albumId);
        return null;
    }

    private async Task LoadKindAsync(string albumId)
    {
        try
        {
            var kind = Formatting.SpecialReleaseKind((await _services.Core.Album(albumId)).Album.ReleaseTypes);
            _kinds[albumId] = kind;
            if (_runAlbumId != albumId || _runBlock.Count == 0) return;
            RunFacts = FactsOfAlbum(kind);
        }
        catch (ReadException)
        {
            _kinds.Remove(albumId);
        }
    }

    /// <summary>The run's name: the album, the playlist, or "Up next".</summary>
    public string RunHeading => RunTitle.Length > 0 ? RunTitle : "Up next";

    /// <summary>Where the playing song is in the run: "song 5 of 11 · 33m left".</summary>
    public string RunPlace { get => _runPlace; private set => Set(ref _runPlace, value); }

    private void BuildPlace(IReadOnlyList<QueueEntry> queue, int? current)
    {
        if (current is not { } index || index >= queue.Count)
        {
            RunPlace = "";
            return;
        }
        var (start, end) = (_runStart, _runStart + _runBlock.Count);
        var left = queue.Skip(index).Take(end - index).Sum(entry => entry.DurationMs);
        RunPlace = Formatting.Facts($"song {index - start + 1} of {end - start}", $"{Formatting.Collection(left)} left");
    }

    private string FactsOfAlbum(string? kind) => Formatting.Facts(kind, Facts(_runBlock, QueueList.ReadSong(_runBlock)?.Year));

    /// <summary>"1998 · 12 songs · 30m".</summary>
    private static string Facts(IReadOnlyList<QueueEntry> entries, int? year) => Formatting.Facts(
        Formatting.Year(year),
        Formatting.Count(entries.Count, "song", "songs"),
        Formatting.Collection(entries.Sum(entry => entry.DurationMs)));
}
