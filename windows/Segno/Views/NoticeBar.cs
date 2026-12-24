using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Views;

/// <summary>
/// The one floating place for what an action says back, above the player bar and also over Now Playing and the mini
/// player: a failure for 4 s, and the dislike toast with Undo. An InfoBar: it says itself to Narrator
/// as it opens. The mini player gets the short form, without the icon; a failure with a title shows only that there.
/// </summary>
public sealed class NoticeBar
{
    private readonly PlaybackViewModel _playback;
    private readonly Button _action = new();
    private bool _short;

    public NoticeBar(PlaybackViewModel playback)
    {
        _playback = playback;
        _action.Command = playback.UndoDislike;
        // Opaque: it lies over covers and pictures.
        var fill = Res.Brush("NoticeBaseBrush");
        View.Resources["InfoBarInformationalSeverityBackgroundBrush"] = fill;
        View.Resources["InfoBarWarningSeverityBackgroundBrush"] = fill;
        playback.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(PlaybackViewModel.Pill) or nameof(PlaybackViewModel.HasToast)
                or nameof(PlaybackViewModel.ToastText) or nameof(PlaybackViewModel.ToastAction)) Show();
        };
        Show();
    }

    public InfoBar View { get; } = new() { IsClosable = false, MaxWidth = 560 };

    public bool Short
    {
        set
        {
            _short = value;
            View.IsIconVisible = !value;
            Show();
        }
    }

    private void Show()
    {
        var pill = _playback.Pill;
        var toast = pill is null && _playback.HasToast;
        var title = pill is null ? "" : _playback.PillTitle;
        var text = pill is not null ? _short && title.Length > 0 ? "" : pill
            : !toast ? null
            : !_short ? _playback.ToastText
            : _playback.ToastAction.Length > 0 ? "Album disliked" : "Dislike undone";
        if (text is null)
        {
            View.IsOpen = false;
            return;
        }
        View.Severity = pill is null ? InfoBarSeverity.Informational : InfoBarSeverity.Warning;
        View.ActionButton = toast && _playback.ToastAction.Length > 0 ? _action : null;
        _action.Content = _playback.ToastAction;
        if (View.IsOpen && View.Title == title && View.Message == text) return;
        // Closed and opened again, so a new text is said too.
        View.IsOpen = false;
        View.Title = title;
        View.Message = text;
        View.IsOpen = true;
    }
}
