using Segno.Client;
using Segno.WinUI.Pages;
using Segno.WinUI.Services;

namespace Segno.WinUI.ViewModels;

/// <summary>One row of Play On: a device, whether it plays when it has the queue, the checkmark or the pending ring.</summary>
public sealed record PlayOnRow(string Id, string Name, string Glyph, bool IsCurrent, string? Status, bool IsPending, RelayCommand Choose)
{
    /// <summary>What it shows and does: rows with the same key are the same.</summary>
    public string Key => string.Join('\t', Id, Name, Glyph, IsCurrent, Status, IsPending);

    public bool HasStatus => Status is not null;
    public bool ShowsCheck => IsCurrent && !IsPending;
}

/// <summary>
/// Play On: "This PC" and the other devices that can play now. Choosing one moves playback there; the row waits with a ring
/// until the new player has it.
/// </summary>
public sealed class PlayOnViewModel : ViewModelBase
{
    private readonly AppServices _services;

    public PlayOnViewModel(AppServices services)
    {
        _services = services;
        services.Music.Changed += OnChanged;
    }

    private void OnChanged() => Raise(nameof(Rows));

    /// <summary>The flyout closed: stop following the live state.</summary>
    public void Detach() => _services.Music.Changed -= OnChanged;

    /// <summary>Raised when a row was chosen: the flyout closes.</summary>
    public event Action? Chosen;

    public IReadOnlyList<PlayOnRow> Rows
    {
        get
        {
            var music = _services.Music;
            var current = music.Output?.Id ?? music.OwnDevice;
            return music.Players.Select(device =>
            {
                var own = device.Id == music.OwnDevice;
                var status = device.Id != current || music.Now is null ? null : music.Plays ? "Playing" : "Paused";
                return new PlayOnRow(device.Id, own ? "This PC" : device.Name, DeviceGlyphs.For(device.Kind), device.Id == current, status,
                    music.MovingTo == device.Id, new RelayCommand(() =>
                    {
                        Chosen?.Invoke();
                        if (device.Id != current) _services.Shell.Playback.Transfer(device.Id);
                    }));
            }).ToList();
        }
    }
}
