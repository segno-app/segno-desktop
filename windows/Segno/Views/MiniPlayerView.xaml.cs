using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>The mini player: the window as a compact overlay, always on top.</summary>
public sealed partial class MiniPlayerView : UserControl
{
    public MiniPlayerView(ShellViewModel shell)
    {
        Shell = shell;
        Playback = shell.Playback;
        InitializeComponent();
        SeekBar.Scrubbing += place => Playback.Scrub = place;
        SeekBar.Committed += Playback.Seek;
    }

    public ShellViewModel Shell { get; }
    public PlaybackViewModel Playback { get; }

    /// <summary>The strip the window is dragged by while it is the mini player.</summary>
    public UIElement DragArea => DragStrip;

    public void FocusPlayer()
    {
        if (!IsLoaded)
        {
            Loaded -= FocusOnceLoaded;
            Loaded += FocusOnceLoaded;
            return;
        }
        if (PlayPauseButton.Focus(FocusState.Programmatic)) return;
        IsTabStop = true;
        Focus(FocusState.Programmatic);
    }

    private void FocusOnceLoaded(object sender, RoutedEventArgs e)
    {
        Loaded -= FocusOnceLoaded;
        FocusPlayer();
    }

    public double Max(double duration) => Math.Max(duration, 1);
}
