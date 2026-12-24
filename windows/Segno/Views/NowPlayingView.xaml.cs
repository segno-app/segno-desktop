using System.ComponentModel;
using Segno.WinUI.Themes;
using Segno.WinUI.ViewModels;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;

namespace Segno.WinUI.Views;

/// <summary>
/// Now Playing: the cover at the left with the song, the artist link, the
/// seek bar and the transport under it; at the right the run the song belongs to (the album, the playlist or Up next, as
/// <see cref="NowPlayingViewModel"/> groups it) with its facts and the album's stars, the whole list without a panel,
/// the playing song marked and the played ones dimmed. No player bar. It lies on the window's backdrop like every
/// page (<see cref="WindowBackdrop"/>).
/// </summary>
public sealed partial class NowPlayingView : UserControl
{

    public NowPlayingView(ShellViewModel shell)
    {
        Shell = shell;
        Model = shell.NowPlayingModel;
        Playback = shell.Playback;
        InitializeComponent();
        ThemeService.TintStars(Stars);
        PlaceLines();
        SeekBar.Scrubbing += place => Playback.Scrub = place;
        SeekBar.Committed += Playback.Seek;
        // On the value itself: UI Automation changes it without ValueChanged.
        Stars.RegisterPropertyChangedCallback(RatingControl.ValueProperty, (_, _) => OnRated(Stars));
        ShowRating();
        Model.PropertyChanged += OnModelChanged;
        Model.SongMoved += otherRun => { if (otherRun) ShowCurrent(); else FollowCurrent(); };
        var rows = new QueueRows(RowList, shell, Model.Rows);
        Model.RowsChanging += KeepSight;
        Model.RowsChanging += rows.KeepPlace;
        Model.RowsChanged += rows.RestorePlace;
        Model.ClearSelection = rows.ClearSelection;
        Page.SizeChanged += (_, e) => ApplyLayout(e.NewSize);
        // when a song starts, the next song's large cover is fetched if it is another album's.
        Playback.PropertyChanged += (_, e) => { if (e.PropertyName == nameof(PlaybackViewModel.CoverId)) PrefetchNextCover(); };
    }

    /// <summary>The album title underlines while the pointer is on it, and only that.</summary>
    private void OnAlbumTitleEnter(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e) =>
        AlbumTitleRun.TextDecorations = Windows.UI.Text.TextDecorations.Underline;

    private void OnAlbumTitleLeave(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e) =>
        AlbumTitleRun.TextDecorations = Windows.UI.Text.TextDecorations.None;

    private void PrefetchNextCover()
    {
        if (Playback.NextCoverId is { } next && next != Playback.CoverId) Cover.Prefetch(next);
    }


    public ShellViewModel Shell { get; }
    public NowPlayingViewModel Model { get; }
    public PlaybackViewModel Playback { get; }

    /// <summary>The cover, where the player bar's cover lands when Now Playing opens.</summary>
    public UIElement CoverElement => CoverFrame;

    public static Brush SongInk(bool current) => Res.Brush(current ? "AlbumTextBrush" : "InkBrush");

    public static Windows.UI.Text.FontWeight SongWeight(bool current) => current ? FontWeights.Medium : FontWeights.Normal;

    public static Visibility Not(bool on) => on ? Visibility.Collapsed : Visibility.Visible;


    private void OnModelChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(NowPlayingViewModel.Rating)) ShowRating();
    }

    /// <summary>Clicking the big cover closes Now Playing again (as on the Mac).</summary>
    private void OnCoverTapped(object sender, Microsoft.UI.Xaml.Input.TappedRoutedEventArgs e) => Shell.ToggleNowPlaying.Execute(null);

    /// <summary>The geometry (NowPlayingLayout), from the page's size only, so nothing moves between songs. Set
    /// in the size change itself: the new sizes are in the same frame as the new window size.</summary>
    private void ApplyLayout(Size page)
    {
        var layout = new NowPlayingLayout(page.Width, page.Height);
        if (layout == _layout) return;
        _layout = layout;
        var cover = layout.Cover;
        CoverFrame.Width = CoverFrame.Height = cover;
        Cover.Width = Cover.Height = cover;
        Left.Width = cover;
        SongTitle.Width = cover;
        Credit.MaxWidth = cover + 12;
        SeekBar.Width = State.Width = Times.Width = Transport.Width = cover;
        PlaceTransport(cover);
        if (layout.IsSplit && Run.Visibility == Visibility.Collapsed) ShowCurrent();
        Run.Visibility = layout.IsSplit ? Visibility.Visible : Visibility.Collapsed;
        Upper.ColumnSpacing = layout.IsSplit ? NowPlayingLayout.Gap : 0;
        Run.Width = Math.Max(0, layout.Panel);
        Run.Height = cover + NowPlayingLayout.UnderCover;
    }

    private NowPlayingLayout? _layout;

    /// <summary>The block under the cover, from the top down: it has the same places for every song.</summary>
    private void PlaceLines()
    {
        Block.Height = NowPlayingLayout.UnderCover;
        // Windows makes the text larger, not a line height.
        SongTitle.LineHeight = SongTitle.Height = NowPlayingLayout.Title;
        // Two more above and below: the ring of the keyboard and long letters.
        Credit.Height = NowPlayingLayout.Credit + 4;
        Times.Height = NowPlayingLayout.Times;
        State.Height = NowPlayingLayout.Times + 4;
        var credit = 16 + NowPlayingLayout.Title + 4;
        var rail = credit + NowPlayingLayout.Credit + 19;
        Canvas.SetTop(Credit, credit - 2);
        Canvas.SetTop(SeekBar, rail - 10);
        Canvas.SetTop(State, rail - 6);
        Canvas.SetTop(Times, rail + 9);
        Canvas.SetTop(Transport, rail + 9 + NowPlayingLayout.Times + 14);
    }

    /// <summary>Play centred on the cover; Previous and Next at ±s, the outer slots at ±2s, s = min(88, (cover − 36) / 4):
    /// 88 at a cover of 388 and more.</summary>
    private void PlaceTransport(double cover)
    {
        var centre = cover / 2;
        var step = Math.Min(88, Math.Floor((cover - 36) / 4));
        void Place(FrameworkElement button, double offset)
        {
            Canvas.SetLeft(button, Math.Round(centre + offset - button.Width / 2));
            Canvas.SetTop(button, Math.Round((Transport.Height - button.Height) / 2));
        }
        Place(PlayPauseButton, 0);
        Place(PreviousButton, -step);
        Place(NextButton, step);
        Place(ShuffleButton, -2 * step);
        Place(DislikeButton, -2 * step);
        Place(RepeatButton, 2 * step);
        Place(SkipAlbumButton, 2 * step);
    }

    /// <summary>Whether the playing song's row was in sight before the rows changed.</summary>
    private bool _wasInSight;
    private bool _gliding;

    /// <summary>At a new song the list glides along only if the song before was in sight and the new one is not fully:
    /// whoever has scrolled away is left alone.</summary>
    private void FollowCurrent()
    {
        var follows = _wasInSight || _gliding;
        Threading.Dispatcher.UIThread.Post(() =>
        {
            if (!follows || Playing is not { } at || FindScrollViewer(RowList) is not { ViewportHeight: > 0 } scroller) return;
            RowList.UpdateLayout();
            if (PlaceOf(at, scroller) is not var (top, height)) PlaceCurrent();
            // At 125 and 150 % a whole row can stand a part of a pixel outside.
            else if (top < -1 || top + height > scroller.ViewportHeight + 1) GlideToCurrent(scroller, top, height);
        });
    }

    /// <summary>When Now Playing opens or another run begins, the playing song stands a third down.</summary>
    public void ShowCurrent() => Threading.Dispatcher.UIThread.Post(PlaceCurrent);

    private void PlaceCurrent()
    {
        RowList.UpdateLayout();
        if (Playing is not { } at || FindScrollViewer(RowList) is not { ViewportHeight: > 0 } scroller) return;
        // The list guesses the heights of the rows it has not made, so it goes to a row, not to a place.
        var height = PlaceOf(at, scroller)?.Height ?? PlaceOf(0, scroller)?.Height ?? SongHeight;
        RowList.ScrollIntoView(Model.Rows[Math.Max(0, at - (int)(scroller.ViewportHeight / height / 3))], ScrollIntoViewAlignment.Leading);
    }

    private void GlideToCurrent(ScrollViewer scroller, double top, double height)
    {
        // Whole rows above it, so that none is cut at the top.
        var third = Math.Floor(scroller.ViewportHeight / height / 3) * height;
        _gliding = scroller.ChangeView(null, scroller.VerticalOffset + top - third, null);
        if (!_gliding) return;
        void OnMoved(object? sender, ScrollViewerViewChangedEventArgs e)
        {
            if (e.IsIntermediate) return;
            scroller.ViewChanged -= OnMoved;
            _gliding = false;
        }
        scroller.ViewChanged += OnMoved;
    }

    private int? Playing => Model.Rows.ToList().FindIndex(row => row is QueueSongRow { IsCurrent: true }) is >= 0 and var at ? at : null;

    /// <summary>Where a row stands in the list's window; null while the list has not made it.</summary>
    private (double Top, double Height)? PlaceOf(int row, ScrollViewer scroller) =>
        RowList.ContainerFromIndex(row) is FrameworkElement { ActualHeight: > 0 } shown
            ? (shown.TransformToVisual(scroller).TransformPoint(default).Y, shown.ActualHeight)
            : null;

    private void KeepSight() =>
        _wasInSight = Playing is { } at && FindScrollViewer(RowList) is { } scroller
            && PlaceOf(at, scroller) is var (top, height) && top + height > 0 && top < scroller.ViewportHeight;

    /// <summary>1.7 times the line of its title, which grows with Windows' text size.</summary>
    public static double SongHeight => 34 * TextGrowth.Of(14);

    public static GridLength NumberWidth => new(28 * TextGrowth.Of(13));

    private static ScrollViewer? FindScrollViewer(DependencyObject root)
    {
        if (root is ScrollViewer found) return found;
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(root); i++)
            if (FindScrollViewer(VisualTreeHelper.GetChild(root, i)) is { } inner) return inner;
        return null;
    }

    private bool _showingRating;

    private void ShowRating()
    {
        _showingRating = true;
        Stars.Value = Model.Rating > 0 ? Model.Rating : -1;
        _showingRating = false;
    }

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

    private void OnRated(RatingControl sender)
    {
        if (_showingRating) return;
        Model.Rating = sender.Value < 0 ? 0 : (int)sender.Value;
    }
}
