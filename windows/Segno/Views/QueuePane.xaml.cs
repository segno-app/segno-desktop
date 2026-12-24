using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Views;

/// <summary>
/// The queue pane: the live queue as album blocks and songs, the playing song marked in the album colour.
/// Clicks, keys and menus are <see cref="QueueRows"/>'; dragging moves the selection (or an album or disc by its header) to
/// the line drawn in the album colour. Edits go to Segno through <see cref="QueueColumnViewModel"/>.
/// </summary>
public sealed partial class QueuePane : UserControl
{

    public QueuePane(ShellViewModel shell)
    {
        Shell = shell;
        Queue = shell.Queue;
        InitializeComponent();
        // The empty state lies over the (empty) list, so drops land on it.
        Canvas.SetZIndex(EmptyState, 1);
        SummaryText.RegisterPropertyChangedCallback(TextBlock.TextProperty, (_, _) => FitSummary());
        Queue.CentreCurrentRequested += CentreCurrent;
        var rows = new QueueRows(Rows, shell, Queue.Rows);
        Queue.RowsChanging += rows.KeepPlace;
        Queue.RowsChanged += rows.RestorePlace;
    }

    public ShellViewModel Shell { get; }
    public QueueColumnViewModel Queue { get; }

    /// <summary>They grow with Windows' text size.</summary>
    public static double SongHeight => 30 * TextGrowth.Of(14);

    public static GridLength NumberWidth => new(22 * TextGrowth.Of(12));

    public static Brush TitleFill(bool current) => Res.Brush(current ? "AlbumTextBrush" : "TextFillColorPrimaryBrush");

    /// <summary>A compilation's song in a block adds its artist.</summary>
    public static string Credit(string blockArtist) => blockArtist.Length > 0 ? $"  {blockArtist}" : "";

    private void CentreCurrent()
    {
        var current = Queue.Rows.OfType<QueueSongRow>().FirstOrDefault(row => row.IsCurrent);
        if (current is not null) Threading.Dispatcher.UIThread.Post(() => Rows.ScrollIntoView(current, ScrollIntoViewAlignment.Leading));
    }

    private void OnHeaderSizeChanged(object sender, SizeChangedEventArgs e) => FitSummary();

    /// <summary>
    /// The summary ("19 songs · 1h 18m") beside the heading where it fits whole, else on its own line under it: never
    /// cut off.
    /// </summary>
    private void FitSummary()
    {
        if (Header.ActualWidth <= 0) return;
        SummaryText.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
        var need = SummaryText.DesiredSize.Width;
        var room = Header.ActualWidth - Header.Padding.Left - Header.Padding.Right - HeaderTitle.ActualWidth
            - HeaderButtons.ActualWidth - 2 * Header.ColumnSpacing;
        var below = need > room + 0.5;
        if (below == (Grid.GetRow(SummaryText) == 1)) return;
        Grid.SetRow(SummaryText, below ? 1 : 0);
        Grid.SetColumn(SummaryText, below ? 0 : 1);
        Grid.SetColumnSpan(SummaryText, below ? 3 : 1);
        SummaryText.Margin = below ? new Thickness(0, 0, 0, 2) : new Thickness(0, 4, 0, 0);
    }

    // ---- Drag to reorder ----

    private AppDrag? _drag;

    /// <summary>For the rows: a list has no way to give its drag a picture when it starts.</summary>
    private Windows.Graphics.Imaging.SoftwareBitmap? _picture;

    private async Task DrawAsync(AppDrag drag)
    {
        _picture = null;
        var picture = await DragPicture.DrawAsync(this, drag);
        if (_drag == drag) _picture = picture;
    }

    private void OnDragStarting(object sender, DragItemsStartingEventArgs e)
    {
        var entries = e.Items.OfType<QueueRow>().SelectMany(row => row.Entries).Distinct().ToList();
        if (entries.Count == 0)
        {
            e.Cancel = true;
            return;
        }
        _drag = AppDrag.Moving(entries, e.Items switch
        {
            [QueueAlbumHeader album] => album.Album,
            [QueueDiscHeader disc] => disc.Title,
            _ => null,
        });
        _ = DrawAsync(_drag);
        e.Data.RequestedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move;
    }

    private void OnDragCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        (_drag, _picture) = (null, null);
        DropLine.Visibility = Visibility.Collapsed;
    }

    private void OnDragOver(object sender, DragEventArgs e)
    {
        if ((_drag ?? AppDrag.Current) is not { } drag)
        {
            e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.None;
            return;
        }
        e.AcceptedOperation = drag.IsMove ? Windows.ApplicationModel.DataTransfer.DataPackageOperation.Move
            : Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        e.DragUIOverride.IsCaptionVisible = false;
        e.DragUIOverride.IsGlyphVisible = false;
        if (_drag is not null && _picture is not null) e.DragUIOverride.SetContentFromSoftwareBitmap(_picture, default);
        var (_, lineY) = DropPlace(e);
        DropLine.Width = Math.Max(0, Rows.ActualWidth - 16);
        Canvas.SetLeft(DropLine, 8);
        Canvas.SetTop(DropLine, lineY - 1);
        DropLine.Visibility = Visibility.Visible;
    }

    private void OnDragLeave(object sender, DragEventArgs e) => DropLine.Visibility = Visibility.Collapsed;

    // ---- Empty queue ----

    private void OnStartDj(object sender, RoutedEventArgs e) => BarFlyouts.ShowStations(StartDjButton, Shell);

    private void OnEmptyDragOver(object sender, DragEventArgs e)
    {
        if (AppDrag.Current is not { IsMove: false } drag)
        {
            e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.None;
            return;
        }
        e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        e.DragUIOverride.IsCaptionVisible = false;
        e.DragUIOverride.IsGlyphVisible = false;
        ShowDropTarget(drag);
    }

    private void OnEmptyDragLeave(object sender, DragEventArgs e) => ShowDropTarget(null);

    private void OnEmptyDrop(object sender, DragEventArgs e)
    {
        ShowDropTarget(null);
        if (AppDrag.Current is not { IsMove: false } drag) return;
        Queue.DropToAdd(drag);
        AppDrag.Current = null;
    }

    /// <summary>The empty column as the drop target while <paramref name="drag"/> is over it; null puts it back.</summary>
    private void ShowDropTarget(AppDrag? drag)
    {
        EmptyOutline.Visibility = drag is null ? Visibility.Collapsed : Visibility.Visible;
        EmptyGlyph.Glyph = drag is null ? "\uE8FD" : "\uE710";
        EmptyHeading.Text = drag is null ? "Nothing queued" : "Drop to add";
        EmptyHelp.Text = drag is null ? "Drag albums, songs or artists here, or let a DJ choose." : drag.Title;
        StartDjButton.Visibility = drag is null ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnDrop(object sender, DragEventArgs e)
    {
        DropLine.Visibility = Visibility.Collapsed;
        if ((_drag ?? AppDrag.Current) is not { } drag) return;
        var (gap, _) = DropPlace(e);
        Queue.Drop(drag, gap);
        _drag = null;
        AppDrag.Current = null;
    }

    /// <summary>The gap the drop goes into, by the place of the song after it, and where the line is drawn, in the list's
    /// coordinates.</summary>
    private (int Gap, double LineY) DropPlace(DragEventArgs e)
    {
        var y = e.GetPosition(Rows).Y;
        var realized = new List<(int Index, double Top, double Height)>();
        for (var i = 0; i < Queue.Rows.Count; i++)
        {
            if (Rows.ContainerFromIndex(i) is not FrameworkElement container) continue;
            var top = container.TransformToVisual(Rows).TransformPoint(default).Y;
            if (top + container.ActualHeight < 0 || top > Rows.ActualHeight) continue;
            realized.Add((i, top, container.ActualHeight));
        }
        var start = Queue.Rows.Count;
        var lineY = realized.Count > 0 ? realized[^1].Top + realized[^1].Height : 0;
        foreach (var (index, top, height) in realized)
        {
            if (y < top + height / 2)
            {
                start = index;
                lineY = top;
                break;
            }
        }
        if (start == Queue.Rows.Count && realized.Count > 0) start = realized[^1].Index + 1;
        var after = Queue.Rows.ElementAtOrDefault(start)?.Entries.FirstOrDefault();
        return (after?.Index ?? Queue.Rows.OfType<QueueSongRow>().Count(), lineY);
    }
}

/// <summary>Picks the queue pane's template by row type.</summary>
public sealed partial class QueueRowSelector : DataTemplateSelector
{
    public DataTemplate? AlbumHeader { get; set; }
    public DataTemplate? DiscHeader { get; set; }
    public DataTemplate? Song { get; set; }
    public DataTemplate? LooseSong { get; set; }

    protected override DataTemplate? SelectTemplateCore(object item) => item switch
    {
        QueueAlbumHeader => AlbumHeader,
        QueueDiscHeader => DiscHeader,
        QueueSongRow { IsLoose: true } => LooseSong,
        _ => Song,
    };

    protected override DataTemplate? SelectTemplateCore(object item, DependencyObject container) => SelectTemplateCore(item);
}
