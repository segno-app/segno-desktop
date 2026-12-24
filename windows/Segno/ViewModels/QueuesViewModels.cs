using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;

namespace Segno.WinUI.ViewModels;

/// <summary>One row of the Queues flyout: its title, when it was played last and on which device, and the covers of its albums.</summary>
/// <param name="Player">Its glyph is empty when the mark already shows the device.</param>
public sealed record QueueSummaryRow(string Id, string Title, PlayingMark? Mark, RelayCommand Open, string Time, KnownDevice? Player, IReadOnlyList<QueuedAlbum> Albums, bool CutBefore, bool CutAfter)
{
    /// <summary>What it shows and does: rows with the same key are the same.</summary>
    public string Key => string.Join('\t', Id, Mark, Title, Time, Player, CutBefore, CutAfter,
        string.Join('\t', Albums.Select(album => $"{album.Cover?.Id} {album.Played} {album.Resume:0.00} {album.Title}")));

    /// <summary>"Snuggles, 17 minutes ago, Work laptop", for the screen reader. The mark says "now" and its device in words.</summary>
    public string Words => string.Join(", ", new[]
    {
        Title, Mark?.Words, Mark is not null && Time == "now" ? null : Time, Player is { Glyph.Length: > 0 } ? Player.Name : null,
    }.Where(word => !string.IsNullOrEmpty(word)));
}

/// <summary>
/// The Queues flyout: the user's queues, last played first, each a row that switches to it where it
/// resumes; New Queue at the foot.
/// </summary>
public sealed class QueuesFlyoutViewModel : ViewModelBase
{
    private readonly AppServices _services;

    public QueuesFlyoutViewModel(AppServices services)
    {
        _services = services;
        services.Music.Changed += OnChanged;
        NewQueue = new RelayCommand(() =>
        {
            Chosen?.Invoke();
            services.Music.Press(new Press.New());
        }, () => services.Music.Entries.Count > 0);
    }

    public event Action? Chosen;

    public RelayCommand NewQueue { get; }

    public void Detach() => _services.Music.Changed -= OnChanged;

    private void OnChanged() => Raise(nameof(Rows));

    public IReadOnlyList<QueueSummaryRow> Rows => _services.Music.Queues.Select(Row).ToList();

    private QueueSummaryRow Row(EarlierQueue queue)
    {
        var music = _services.Music;
        var live = queue.Id == music.Queue?.Id;
        var time = live && music.Plays ? "now" : queue.PlayedAt.AsTime() is { } at ? Formatting.Ago(at, DateTimeOffset.Now) : "";
        var open = new RelayCommand(() =>
        {
            Chosen?.Invoke();
            if (!live) music.Press(new Press.Switch(queue.Id));
        });
        var by = queue.PlayedBy;
        if (live && music.Holder is { } holder)
        {
            var device = music.Live?.Devices.FirstOrDefault(one => one.Id == holder);
            by = new Writer(holder, device?.Name ?? "", device?.Kind);
        }
        var player = KnownDevice.Of(by, music.OwnDevice);
        if (live && by?.DeviceId == (music.Output?.Id ?? music.OwnDevice)) player = player is null ? null : player with { Glyph = "" };
        return new QueueSummaryRow(queue.Id, queue.Title.Length > 0 ? queue.Title : "Queue", live ? PlayingMark.Of(music) : null, open,
            time, player, queue.Albums, queue.CutBefore, queue.CutAfter);
    }
}

/// <summary>One DJ of the DJ flyout.</summary>
public sealed record StationRow(Station Station, bool IsRunning, RelayCommand Choose)
{
    public string Key => $"{Station.Id}\t{IsRunning}";
    public string Name => Station.Name;
    public string Summary => Station.Summary;
    public string Description => Station.Description;

    /// <summary>Segno's icon keyword as a glyph; an unknown one shows as the radio.</summary>
    public string Icon => Station.Icon switch
    {
        "heart" => Segno.WinUI.Glyph.Heart,
        "bolt" => Segno.WinUI.Glyph.Bolt,
        _ => "", // the DJ's waves: Controls.DjIcon
    };

    /// <summary>Segoe Fluent Icons has no sparkle or leaf : the Fluent UI System Icons' ones are drawn here as paths.</summary>
    public string? IconPath => Station.Icon switch
    {
        "sparkle" => "M8,0 C8,4.5 11.5,8 16,8 C11.5,8 8,11.5 8,16 C8,11.5 4.5,8 0,8 C4.5,8 8,4.5 8,0 Z",
        "leaf" => "M1.5,14.5 C1.5,6.5 6.5,1.5 14.5,1.5 C14.5,9.5 9.5,14.5 1.5,14.5 Z M1.5,14.5 L8,8",
        _ => null,
    };
    public bool HasIconPath => IconPath is not null;
}

/// <summary>The DJ flyout: one row per DJ; a click starts it.</summary>
public sealed class DjFlyoutViewModel : ViewModelBase
{
    private readonly AppServices _services;

    public DjFlyoutViewModel(AppServices services)
    {
        _services = services;
        services.Music.Changed += OnChanged;
        _ = LoadAsync();
    }

    public void Detach() => _services.Music.Changed -= OnChanged;

    private void OnChanged() => Raise(nameof(Rows));

    /// <summary>Why there are no rows.</summary>
    public string? Failure { get; private set; }

    private async Task LoadAsync()
    {
        try
        {
            await _services.Music.ReadStationsAsync();
        }
        catch (ReadException error)
        {
            Failure = Words.Of(error);
        }
        Raise(nameof(Rows));
    }

    public IReadOnlyList<StationRow> Rows => _services.Music.Stations.Select(station => new StationRow(station,
        _services.Music.Queue?.Station == station.Id,
        new RelayCommand(() => _services.Music.Load(new Load.Station(station.Id))))).ToList();
}
