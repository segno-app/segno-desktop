using System.ComponentModel;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace Segno.WinUI.Views;

public sealed partial class PlayerBar : UserControl, INotifyPropertyChanged
{
    /// <summary>False while Play is off.</summary>
    public bool FocusPlay() => PlayButton.Focus(Microsoft.UI.Xaml.FocusState.Programmatic);

    public PlayerBar(ShellViewModel shell)
    {
        Shell = shell;
        Playback = shell.Playback;
        InitializeComponent();
        Playback.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(PlaybackViewModel.Artist) or nameof(PlaybackViewModel.AlbumName) or nameof(PlaybackViewModel.Entry) or nameof(PlaybackViewModel.Title))
                Raise(nameof(SongLine));
        };
        var playOn = new DeviceButtons(shell, PlayOnButton, FlyoutPlacementMode.Top, VolumePart);
        void Fit(double window)
        {
            VolumeBar.Width = window < MainWindow.NarrowWindow ? 64 : 100;
            // This PC's button, the line and mute with their gaps: another device's button takes all of it.
            playOn.Width = VolumeBar.Width + 83;
            RightColumn.MinWidth = VolumeBar.Width + 83 + 8;
        }
        Fit(MainWindow.NarrowWindow);
        SizeChanged += (_, e) => Fit(e.NewSize.Width);
        PageTransitions.BarCover = CoverButton;
        Microsoft.UI.Xaml.Hosting.ElementCompositionPreview.GetElementVisual(Opener).Opacity = 0;
        // Drag the playing song onto the queue (it goes in again where it is dropped).
        DragSources.Make(SongArea, () => Playback.Entry is { } entry
            ? Segno.WinUI.Services.AppDrag.ForSongs([(entry.SongId, entry.Title)], entry.CoverId)
            : null);
        SeekBar.Scrubbing += place => Playback.Scrub = place;
        SeekBar.Committed += Playback.Seek;
        VolumeBar.Scrubbing += place => { if (place is { } volume) Playback.Volume = volume; };
        VolumeBar.Committed += volume => Playback.Volume = volume;
    }

    public ShellViewModel Shell { get; }
    public PlaybackViewModel Playback { get; }

    public event PropertyChangedEventHandler? PropertyChanged;

    /// <summary>"Artist · Album", also while another device plays (the Play on button names it).</summary>
    public string SongLine => Formatting.Facts(Playback.Artist, Playback.AlbumName);

    public Visibility Hide(bool on) => on ? Visibility.Collapsed : Visibility.Visible;


    private void OnSongEntered(object sender, PointerRoutedEventArgs e) => ShowOpener(true);

    private void OnSongExited(object sender, PointerRoutedEventArgs e) => ShowOpener(false);

    private void OnSongClick(object sender, RoutedEventArgs e) => Shell.ToggleNowPlaying.Execute(null);

    /// <summary>The expand glyph over the cover: in 0.12 s, out 0.18 s, nothing moves.</summary>
    private void ShowOpener(bool on)
    {
        var visual = Microsoft.UI.Xaml.Hosting.ElementCompositionPreview.GetElementVisual(Opener);
        var fade = visual.Compositor.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(1, on ? 1 : 0);
        fade.Duration = TimeSpan.FromMilliseconds(PageTransitions.Animates ? (on ? 120 : 180) : 1);
        visual.StartAnimation("Opacity", fade);
    }


    private void Raise(string name) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
}
