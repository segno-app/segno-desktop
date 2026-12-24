using Segno.WinUI.Controls;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views.Rows;

/// <summary>Artist rows of the browse lists: the round pictures of Recently played and the list rows.</summary>
public static class ArtistViews
{
    /// <summary>A round picture with the name under it; the playing artist has the playing mark.</summary>
    public static FrameworkElement Circle(ArtistItem artist, double size, double width)
    {
        var name = new TextBlock
        {
            FontSize = 13,
            TextAlignment = TextAlignment.Center,
        };
        var marked = new MarkedName(name) { HorizontalAlignment = HorizontalAlignment.Center, MaxWidth = width };
        var panel = new StackPanel { Width = width };
        panel.Children.Add(new CoverImage { CoverId = artist.CoverId, IsCircle = true, Width = size, Height = size, PlaceholderGlyph = "\uE77B" });
        marked.Margin = new Thickness(0, 8, 0, 0);
        panel.Children.Add(marked);
        var button = Wrap(panel, artist, new Thickness(0, 4, 0, 4));
        Mark(button, marked, artist);
        return button;
    }

    /// <summary>The playing mark before an artist's name, which stays white. A screen reader says <paramref name="words"/>
    /// after the name.</summary>
    public static void Mark(Button button, MarkedName name, ArtistItem artist, string? words = null)
    {
        name.Name.Text = artist.Name;
        void Paint()
        {
            var mark = artist.Mark;
            name.Show(mark, lit: false);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,
                string.Join(", ", new[] { artist.Name, words, mark?.Words }.Where(part => part is not null)));
        }
        Paint();
        Following.Playback(button, Paint);
    }

    /// <summary>One row of the list: picture, name, "3 albums", chevron.</summary>
    public static FrameworkElement Row(ArtistItem artist)
    {
        var grid = new Grid { ColumnSpacing = 12, Height = 52 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new CoverImage { CoverId = artist.CoverId, IsCircle = true, Width = 40, Height = 40, PlaceholderGlyph = "\uE77B" });
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var name = new MarkedName(new TextBlock());
        text.Children.Add(name);
        if (artist.AlbumsText.Length > 0) text.Children.Add(new TextBlock { Text = artist.AlbumsText, Style = Res.Style("Caption") });
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        var chevron = new FontIcon { Glyph = "\uE76C", FontSize = 11, Foreground = Res.Brush("TextFillColorTertiaryBrush") };
        Grid.SetColumn(chevron, 2);
        grid.Children.Add(chevron);
        var button = Wrap(grid, artist, new Thickness(8, 0, 8, 0));
        Mark(button, name, artist);
        button.HorizontalAlignment = HorizontalAlignment.Stretch;
        button.HorizontalContentAlignment = HorizontalAlignment.Stretch;
        return button;
    }

    private static Button Wrap(FrameworkElement content, ArtistItem artist, Thickness padding)
    {
        var button = new Button { Content = content, Style = Res.Style("ListTile"), Padding = padding, Command = artist.Open };
        button.ContextFlyout = Menus.ForArtist(artist);
        button.DoubleTapped += (_, _) => artist.Play.Execute(null);
        // Drag an artist onto the queue: all their albums go in.
        DragSources.Make(button, () => Segno.WinUI.Services.AppDrag.ForArtist(artist));
        return button;
    }

}

/// <summary>Recently played artists: a page of round pictures with ‹ › when there are more.</summary>
public sealed partial class ArtistShelfRowView : StackPanel
{
    private ArtistShelfRow? _row;
    private StackPanel? _line;

    public ArtistShelfRowView()
    {
        Loaded += (_, _) => { if (_row is { } row) { row.Spacing.Changed -= Respace; row.Spacing.Changed += Respace; Respace(); } };
        Unloaded += (_, _) => { if (_row is { } row) row.Spacing.Changed -= Respace; };
    }

    public ArtistShelfRow? Row
    {
        get => _row;
        set
        {
            if (_row is { } old)
            {
                old.Shelf.PropertyChanged -= OnShelfChanged;
                old.Spacing.Changed -= Respace;
            }
            _row = value;
            if (value is not null)
            {
                value.Shelf.PropertyChanged += OnShelfChanged;
                if (IsLoaded) value.Spacing.Changed += Respace;
            }
            Draw();
        }
    }

    private void OnShelfChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName == "Visible") Draw();
    }

    private void Draw()
    {
        Children.Clear();
        if (_row is not { } row) return;
        var head = new Grid { Height = 32, Margin = new Thickness(0, 0, 0, 12) };
        head.Children.Add(new TextBlock { Text = "Recently played", Style = Res.Style("SectionTitle"), VerticalAlignment = VerticalAlignment.Center });
        if (row.Shelf.HasPages)
        {
            var arrows = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, HorizontalAlignment = HorizontalAlignment.Right };
            arrows.Children.Add(Arrow("\uE76B", row.Shelf.Previous, "Newer"));
            arrows.Children.Add(Arrow("\uE76C", row.Shelf.Next, "Older"));
            head.Children.Add(arrows);
        }
        Children.Add(head);
        _line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = row.Spacing.Gap };
        foreach (var cell in row.Shelf.Visible) _line.Children.Add(ArtistViews.Circle(cell.Item, cell.Width, row.Item));
        Children.Add(_line);
    }

    private void Respace()
    {
        if (_line is not null && _row is { } row) _line.Spacing = row.Spacing.Gap;
    }

    private static Button Arrow(string glyph, System.Windows.Input.ICommand command, string tip)
    {
        var button = new Button { Width = 32, Height = 32, Padding = new Thickness(0), Command = command, Content = new FontIcon { Glyph = glyph, FontSize = 12 } };
        ToolTipService.SetToolTip(button, tip);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, tip);
        return button;
    }
}

/// <summary>Up to three artists side by side under a letter.</summary>
public sealed partial class ArtistTripleRowView : Grid
{
    private ArtistTripleRow? _row;

    public ArtistTripleRow? Row
    {
        get => _row;
        set
        {
            if (ReferenceEquals(value, _row)) return;
            _row = value;
            Children.Clear();
            ColumnDefinitions.Clear();
            if (value is null) return;
            ColumnSpacing = value.Gap;
            for (var i = 0; i < value.Columns; i++) ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            for (var i = 0; i < value.Cells.Count; i++)
            {
                var row = ArtistViews.Row(value.Cells[i].Item);
                SetColumn(row, i);
                Children.Add(row);
            }
        }
    }
}

