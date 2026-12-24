using Segno.WinUI.Controls;
using Segno.WinUI.Pages;
using Segno.WinUI.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Views.Rows;

/// <summary>A song line of a list (album tracks, playlist, search songs): number or small cover, title (and a
/// line under it), length; a fill on hover, double-click plays, right-click shows the song menu. The playing song
/// has the playing mark and its title in the album text colour; an unfinished song shows "0:58 of 3:22" as its length. A click
/// selects (Ctrl and Shift as in Windows lists, SongSelection); a drag takes the song, or the selection it is in, to
/// the queue. By keyboard: Tab and the arrows move between the songs, Enter plays, Space selects, the menu key shows
/// the menu. Not a ListView item: the rows of a page share its one scroller with the headings between them.</summary>
public sealed partial class SongRowView : ContentControl
{
    private readonly Grid _line = new() { CornerRadius = new CornerRadius(4), Padding = new Thickness(14, 0, 14, 0), ColumnSpacing = 12 };
    private Action? _draw;
    private AlbumSongRow? _albumRow;
    private PlayingMark? _drawnMark;
    /// <summary>What a list song's length said (<see cref="SongItem.Stopped"/>).</summary>
    private string? _drawnStop;
    private bool _hover;
    private bool _best;

    /// <summary>The columns of an album's songs, also of the heads above them.</summary>
    public static GridLength NumberWidth => new(22 * TextGrowth.Of(13));
    public static GridLength LengthWidth => new(90 * TextGrowth.Of(13));

    public SongRowView()
    {
        Height = 40;
        CornerRadius = new CornerRadius(4);
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        VerticalContentAlignment = VerticalAlignment.Stretch;
        IsTabStop = true;
        UseSystemFocusVisuals = true;
        Content = _line;
        Paint();
        PointerEntered += (_, _) => { _hover = true; Paint(); };
        PointerExited += (_, _) => { _hover = false; Paint(); };
        Tapped += OnTapped;
        DoubleTapped += (_, _) => Song?.Play.Execute(null);
        ContextRequested += OnContextRequested;
        Loaded += (_, _) =>
        {
            SongSelection.Changed -= Paint;
            SongSelection.Changed += Paint;
            Paint();
            if (_albumRow is null) return;
            _albumRow.Changed -= Redraw;
            _albumRow.Changed += Redraw;
            Redraw();
        };
        Unloaded += (_, _) =>
        {
            SongSelection.Changed -= Paint;
            _hover = false;
            if (_albumRow is not null) _albumRow.Changed -= Redraw;
        };
        Following.Playback(this, () =>
        {
            if (Song is not { } song) return;
            if (song.Mark != _drawnMark || (_albumRow is null && song.Stopped != _drawnStop)) Redraw();
        });
        DragSources.Make(this, () => Song is { } song
            && SongSelection.For(song) is { Count: > 0 } songs
            ? AppDrag.ForSongs(songs.Select(item => (item.Id, item.Title)).ToList(), songs[0].CoverId)
            : null);
    }

    /// <summary>Selected: white 9 % (Windows list selection, without its accent pill: the album colour marks the
    /// playing song). Hover over it: 12 %. What Enter opens in Search is always in its box.</summary>
    private void Paint()
    {
        var selected = Song is { } song && SongSelection.Contains(song);
        _line.Background = selected
            ? Res.Brush(_hover ? "RowSelectedHoverBrush" : "RowSelectedBrush")
            : _best && _hover ? Res.Brush("BestHoverBrush")
            : _best || _hover ? Res.Brush("SubtleFillColorSecondaryBrush") : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
    }

    private static bool Down(Windows.System.VirtualKey key) =>
        Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);

    private void Select() =>
        SongSelection.Click(Song!, Down(Windows.System.VirtualKey.Control), Down(Windows.System.VirtualKey.Shift));

    private void OnTapped(object sender, TappedRoutedEventArgs e)
    {
        if (Song is null) return;
        Focus(FocusState.Pointer);
        Select();
    }

    protected override void OnKeyDown(KeyRoutedEventArgs e)
    {
        if (Song is { } song)
        {
            switch (e.Key)
            {
                case Windows.System.VirtualKey.Enter:
                    song.Play.Execute(null);
                    e.Handled = true;
                    return;
                case Windows.System.VirtualKey.Space: // With Ctrl; alone it plays and pauses (Services/Shortcuts.cs).
                    Select();
                    e.Handled = true;
                    return;
                case Windows.System.VirtualKey.Up or Windows.System.VirtualKey.Down:
                    e.Handled = Step(e.Key == Windows.System.VirtualKey.Up ? FocusNavigationDirection.Up : FocusNavigationDirection.Down);
                    if (e.Handled) return;
                    break;
            }
        }
        base.OnKeyDown(e);
    }

    /// <summary>To the row above or below in the same list; past its end the key scrolls the page as before.</summary>
    private bool Step(FocusNavigationDirection direction)
    {
        DependencyObject? list = VisualTreeHelper.GetParent(this);
        while (list is not null and not ItemsRepeater and not StackPanel) list = VisualTreeHelper.GetParent(list);
        return list is not null
            && FocusManager.FindNextElement(direction, new FindNextElementOptions { SearchRoot = list }) is UIElement next
            && next.Focus(FocusState.Keyboard);
    }

    public SongItem? Song { get; private set; }

    private void Redraw() => _draw?.Invoke();

    /// <summary>An album song: track number, title, length (or "0:58 of 3:22").</summary>
    public void ShowAlbumSong(AlbumSongRow row)
    {
        _albumRow = row;
        // Reads the length at each drawing: the "0:58 of 3:22" moves.
        _draw = () => Show(row.Item, number: row.Item.Number, cover: false, subtitle: null, length: row.LengthText);
        _draw();
    }

    /// <summary>A song with its cover and "artist · album" under the title (playlist, search).</summary>
    /// <param name="best">Enter in the search box opens its album.</param>
    public void ShowListSong(SongItem song, bool best = false)
    {
        _best = best;
        Height = 48 * TextGrowth.Of(14);
        _line.Padding = new Thickness(12, 0, 12, 0);
        _draw = () =>
        {
            _drawnStop = song.Stopped;
            Show(song, number: null, cover: true, subtitle: song.Subtitle, length: _drawnStop ?? song.Length);
        };
        _draw();
    }

    private void Show(SongItem song, string? number, bool cover, string? subtitle, string length)
    {
        Song = song;
        var mark = _drawnMark = song.Mark;
        Paint();
        _line.Children.Clear();
        _line.ColumnDefinitions.Clear();
        _line.ColumnDefinitions.Add(new ColumnDefinition { Width = cover ? GridLength.Auto : NumberWidth });
        _line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _line.ColumnDefinitions.Add(new ColumnDefinition { Width = cover ? GridLength.Auto : LengthWidth });
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(this,
            string.Join(", ", new[] { song.Title, _best ? SearchViews.BestWords : null, subtitle, length, mark?.Words }.Where(part => !string.IsNullOrEmpty(part))));

        if (cover)
        {
            _line.Children.Add(new AlbumCover { CoverId = song.CoverId, PlayCommand = song.Play, PlayName = "Play song", Size = 40, HoverOnSelf = true });
        }
        else if (mark is not null)
        {
            var icon = MarkedName.NewMark();
            icon.HorizontalAlignment = HorizontalAlignment.Left;
            MarkedName.Draw(icon, mark);
            _line.Children.Add(icon);
        }
        else
        {
            _line.Children.Add(new TextBlock
            {
                Text = number ?? "", FontSize = 13, VerticalAlignment = VerticalAlignment.Center,
                Foreground = Res.Brush("TextFillColorSecondaryBrush"),
            });
        }

        var title = new MarkedName(new TextBlock { Text = song.Title });
        title.Show(cover ? mark : null, lit: mark is not null);
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(title);
        if (!string.IsNullOrEmpty(subtitle)) text.Children.Add(new TextBlock { Text = subtitle, Style = Res.Style("Caption") });
        Grid.SetColumn(text, 1);
        _line.Children.Add(text);

        var len = new TextBlock
        {
            Text = length,
            FontSize = 13,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = Res.Brush("TextFillColorSecondaryBrush"),
        };
        Grid.SetColumn(len, 2);
        _line.Children.Add(len);
        if (!_best) return;
        var sign = SearchViews.ReturnSign();
        _line.ColumnDefinitions.Insert(2, new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(sign, 2);
        Grid.SetColumn(len, 3);
        _line.Children.Add(sign);
    }

    private void OnContextRequested(UIElement sender, ContextRequestedEventArgs e)
    {
        if (Song is null) return;
        var songs = SongSelection.For(Song);
        var menu = songs.Count > 1 ? Menus.ForSongs(songs) : Menus.ForSong(Song, showAlbum: _albumRow is null);
        if (e.TryGetPosition(this, out var at)) menu.ShowAt(this, at);
        else menu.ShowAt(this);
        e.Handled = true;
    }

    /// <summary>Screen readers and UI Automation see a list item: Invoke plays it, SelectionItem selects it.</summary>
    protected override AutomationPeer OnCreateAutomationPeer() => new RowPeer(this);

    private sealed partial class RowPeer(SongRowView row) : FrameworkElementAutomationPeer(row), IInvokeProvider, ISelectionItemProvider
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.ListItem;

        protected override object? GetPatternCore(PatternInterface pattern) =>
            pattern is PatternInterface.Invoke or PatternInterface.SelectionItem ? this : base.GetPatternCore(pattern);

        public void Invoke() => row.Song?.Play.Execute(null);

        public bool IsSelected => row.Song is { } song && SongSelection.Contains(song);
        public IRawElementProviderSimple? SelectionContainer => null;

        public void Select()
        {
            if (row.Song is { } song) SongSelection.Click(song, ctrl: false, shift: false);
        }

        public void AddToSelection()
        {
            if (!IsSelected && row.Song is { } song) SongSelection.Click(song, ctrl: true, shift: false);
        }

        public void RemoveFromSelection()
        {
            if (IsSelected) SongSelection.Click(row.Song!, ctrl: true, shift: false);
        }
    }
}

/// <summary>Album song row for the row templates.</summary>
public sealed partial class AlbumSongRowView : ContentControl
{
    public AlbumSongRowView()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        // The row inside is the tab stop.
        IsTabStop = false;
    }

    public AlbumSongRow? Row
    {
        set
        {
            if (value is null) { Content = null; return; }
            var view = new SongRowView();
            view.ShowAlbumSong(value);
            Content = view;
        }
    }
}

/// <summary>A song with cover and subtitle (playlist, search) for the row templates.</summary>
public sealed partial class ListSongRowView : ContentControl
{
    public ListSongRowView()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        IsTabStop = false;
    }

    public SongItem? Song
    {
        set
        {
            if (value is null) { Content = null; return; }
            var view = new SongRowView();
            view.ShowListSong(value);
            Content = view;
        }
    }
}

public sealed partial class SearchSongRowView : ContentControl
{
    public SearchSongRowView()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        IsTabStop = false;
    }

    public SearchSongRow? Row
    {
        set
        {
            if (value is null) { Content = null; return; }
            var view = new SongRowView();
            view.ShowListSong(value.Item, value.Best);
            Content = view;
        }
    }
}

/// <summary>"Disc 2 · Live" with its length at the right; dragged, the disc's songs go to the queue.</summary>
public sealed partial class DiscRowView : Grid
{
    private DiscRow? _row;

    public DiscRowView()
    {
        Margin = new Thickness(14, 16, 14, 4);
        Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        DragSources.Make(this, () => _row is { } row ? Segno.WinUI.Services.AppDrag.ForDisc(row.AlbumId, row.Number, row.Title, row.CoverId) : null);
    }

    public DiscRow? Row
    {
        set
        {
            _row = value;
            Children.Clear();
            if (value is null) return;
            var caption = Res.Style("Caption");
            Children.Add(new TextBlock { Style = caption, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, Text = value.Title });
            Children.Add(new TextBlock { Style = caption, HorizontalAlignment = HorizontalAlignment.Right, Text = value.Length });
        }
    }
}
