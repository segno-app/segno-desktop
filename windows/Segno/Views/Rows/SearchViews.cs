using Segno.WinUI.Controls;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views.Rows;

/// <summary>The search results: tiles of artists and albums, and the headings of the kinds.</summary>
public static class SearchViews
{
    /// <summary>A round 52 picture with the name and "2 albums".</summary>
    public static Button ArtistTile(ArtistItem artist, bool best)
    {
        var name = new MarkedName(new TextBlock());
        var button = Tile(new CoverImage { CoverId = artist.CoverId, IsCircle = true, Width = 52, Height = 52, PlaceholderGlyph = "\uE77B" }, name, artist.AlbumsText, best);
        button.Command = artist.Open;
        button.ContextFlyout = Menus.ForArtist(artist);
        ArtistViews.Mark(button, name, artist, words: best ? BestWords : null);
        DragSources.Make(button, () => Segno.WinUI.Services.AppDrag.ForArtist(artist));
        return button;
    }

    /// <summary>A 52 cover with the album's name and "artist · year".</summary>
    public static Button AlbumTile(AlbumItem album, bool best)
    {
        var name = new MarkedName(new TextBlock { Text = album.Name });
        var button = Tile(new AlbumCover { Item = album, Size = 52, HoverOnSelf = true }, name, album.Subtitle, best);
        button.Command = album.Open;
        button.ContextFlyout = Menus.ForAlbum(album);
        button.DoubleTapped += (_, _) => album.Play.Execute(null);
        void Paint()
        {
            var mark = album.Mark;
            name.Show(mark, lit: mark is not null);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,
                string.Join(", ", new[] { album.Name, best ? BestWords : null, mark?.Words }.Where(part => part is not null)));
        }
        Paint();
        Following.Playback(button, Paint);
        DragSources.Make(button, () => Segno.WinUI.Services.AppDrag.ForAlbum(album));
        return button;
    }

    /// <summary>What a screen reader says after the name of what Enter opens.</summary>
    public const string BestWords = "opens with Enter";

    /// <summary>The Return key's sign, at the end of the box.</summary>
    public static FontIcon ReturnSign() => new()
    {
        Glyph = "\uE751", FontSize = 14, VerticalAlignment = VerticalAlignment.Center, Foreground = Res.Brush("TextFillColorSecondaryBrush"),
    };

    private static Button Tile(FrameworkElement picture, MarkedName name, string words, bool best)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.Children.Add(picture);
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(name);
        text.Children.Add(new TextBlock { Text = words, Style = Res.Style("Caption") });
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        var button = new Button { Content = grid, Style = Res.Style("ListTile"), MinHeight = 64, Padding = new Thickness(12, 0, 12, 0) };
        if (!best) return button;
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var sign = ReturnSign();
        Grid.SetColumn(sign, 2);
        grid.Children.Add(sign);
        button.Background = Res.Brush("SubtleFillColorSecondaryBrush");
        button.Resources["ButtonBackgroundPointerOver"] = Res.Brush("BestHoverBrush");
        return button;
    }

    /// <summary>"Albums 31" with "Show all" at the right in the album text colour.</summary>
    public static FrameworkElement Heading(string title, int total, System.Windows.Input.ICommand? showAll)
    {
        var grid = new Grid();
        grid.Children.Add(Res.CountedTitle(title, total));
        if (showAll is not null)
        {
            var link = new HyperlinkButton
            {
                Content = new TextBlock { Text = "Show all", Foreground = Res.Brush("AlbumTextBrush") },
                Command = showAll,
                HorizontalAlignment = HorizontalAlignment.Right,
                Padding = new Thickness(0),
            };
            grid.Children.Add(link);
        }
        return grid;
    }
}

public sealed partial class SearchHeadingRowView : ContentControl
{
    public SearchHeadingRowView()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        // 20 below the kind before it, whose last row leaves 4.
        Margin = new Thickness(0, 16, 0, 12);
        IsTabStop = false;
    }

    public SearchHeadingRow? Row { set => Content = value is null ? null : SearchViews.Heading(value.Title, value.Total, value.ShowAll); }
}

public sealed partial class SearchTilesRowView : Grid
{
    public SearchTilesRowView()
    {
        ColumnSpacing = SearchPageViewModel.Gap;
        Margin = new Thickness(0, 0, 0, 4);
    }

    public SearchTilesRow? Row
    {
        set
        {
            Children.Clear();
            ColumnDefinitions.Clear();
            if (value is null) return;
            for (var i = 0; i < value.Columns; i++) ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            for (var i = 0; i < value.Items.Count; i++)
            {
                var best = value.Best && i == 0;
                var tile = value.Items[i] is AlbumItem album ? SearchViews.AlbumTile(album, best) : SearchViews.ArtistTile((ArtistItem)value.Items[i], best);
                SetColumn(tile, i);
                Children.Add(tile);
            }
        }
    }
}
