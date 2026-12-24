using System.ComponentModel;
using Segno.WinUI.Controls;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>The DJ and Queues buttons in the title bar. While a DJ is on, its name stands beside the DJ button's sign, both in
/// the ink of the buttons beside them.</summary>
public sealed class DjAndQueues
{
    private readonly PlaybackViewModel _playback;
    private readonly Button _dj;
    private string? _shown;

    public DjAndQueues(ShellViewModel shell, Button dj, Button queues)
    {
        (_playback, _dj) = (shell.Playback, dj);
        dj.Click += (_, _) => BarFlyouts.ShowStations(dj, shell);
        queues.Click += (_, _) => BarFlyouts.ShowQueues(queues, shell);
        _playback.PropertyChanged += OnPlaybackChanged;
        Show();
    }

    private string? Name => _playback.IsStation && _playback.StationName is { Length: > 0 } name ? name : null;

    private void OnPlaybackChanged(object? sender, PropertyChangedEventArgs e)
    {
        // Every change in playback raises them.
        if (e.PropertyName is nameof(PlaybackViewModel.StationName) && Name != _shown) Show();
    }

    private void Show()
    {
        _shown = Name;
        var words = _shown is null ? "DJ" : $"DJ: {_shown}";
        AutomationProperties.SetName(_dj, words);
        ToolTipService.SetToolTip(_dj, words);
        DeviceButtons.Chip(_dj, "", _shown, null, null, "InkBrush", DjIcon.Create(Res.Brush("InkBrush")));
    }
}
