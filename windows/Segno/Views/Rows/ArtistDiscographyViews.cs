using Segno.WinUI.Controls;
using Segno.WinUI.Pages;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views.Rows;

/// <summary>"Albums 9" over a part of the discography in the app's section heading style (16 semibold, like Home's
/// "Recently played"; the count in grey); the first part has the order toggle at its right.</summary>
public sealed partial class ArtistSectionRowView : Grid
{
    private ArtistSectionRow? _row;

    public ArtistSectionRowView() => Margin = new Thickness(10, 26, 0, 8);

    public ArtistSectionRow? Row
    {
        get => _row;
        set
        {
            if (ReferenceEquals(value, _row)) return;
            if (_row is not null) _row.Page.PropertyChanged -= OnPageChanged;
            _row = value;
            if (_row is { Sortable: true }) _row.Page.PropertyChanged += OnPageChanged;
            Draw();
        }
    }

    /// <summary>The order's words and its button, which stays and keeps the focus when the order turns round.</summary>
    private (TextBlock Words, Button Toggle)? _order;

    private void OnPageChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(ArtistPageViewModel.OrderLabel)) SayOrder();
    }

    private void SayOrder()
    {
        if (_row is not { } row || _order is not var (words, toggle)) return;
        words.Text = row.Page.OrderLabel;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, "Order: " + row.Page.OrderLabel);
    }

    private void Draw()
    {
        _order = null;
        Children.Clear();
        ColumnDefinitions.Clear();
        if (_row is not { } row) return;
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Children.Add(Res.CountedTitle(row.Title, row.Count));
        if (!row.Sortable) return;
        var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        label.Children.Add(new FontIcon { Glyph = "\uE8CB", FontSize = 12 });
        var words = new TextBlock { FontSize = 12 };
        label.Children.Add(words);
        var toggle = new Button
        {
            Content = label, Height = 28, Padding = new Thickness(8, 0, 8, 0), Margin = new Thickness(0, 0, 10, 0),
            HorizontalAlignment = HorizontalAlignment.Right, Command = row.Page.ToggleOrder,
            Style = Res.Style("ListTile"),
        };
        toggle.HorizontalAlignment = HorizontalAlignment.Right;
        ToolTipService.SetToolTip(toggle, "Oldest first / Newest first");
        _order = (words, toggle);
        SayOrder();
        SetColumn(toggle, 1);
        Children.Add(toggle);
    }
}

/// <summary>
/// One release of the discography: a 72 row with the year in the album text colour, the 64 cover with its
/// marks, the title (the album text colour while it plays) and its runtime. A click opens it, a double-click plays it,
/// a right-click shows its menu (rating included); it drags onto the queue like a card.
/// </summary>
public sealed partial class ArtistAlbumRowView : Button
{
    private const double Cover = 64;
    private readonly AlbumCover _cover = new() { Size = Cover };
    private readonly TextBlock _year = new() { Width = 38, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock _title = new() { FontSize = 15, FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis };
    private readonly TextBlock _line = new() { FontSize = 12, Margin = new Thickness(0, 2, 0, 0), TextTrimming = TextTrimming.CharacterEllipsis };
    private ArtistAlbumRow? _row;

    public ArtistAlbumRowView()
    {
        Style = Res.Style("ListTile");
        Height = 72;
        Padding = new Thickness(10, 0, 10, 0);
        _year.Foreground = Res.Brush("AlbumTextBrush");
        _line.Foreground = Res.Brush("TextFillColorSecondaryBrush");
        var grid = new Grid { ColumnSpacing = 14 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.Children.Add(_year);
        Grid.SetColumn(_cover, 1);
        grid.Children.Add(_cover);
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(_title);
        text.Children.Add(_line);
        Grid.SetColumn(text, 2);
        grid.Children.Add(text);
        Content = grid;

        Click += (_, _) =>
        {
            if (_row is null) return;
            PageTransitions.PrepareCover(_cover.Image);
            _row.Item.Open.Execute(null);
        };
        DoubleTapped += (_, _) => _row?.Item.Play.Execute(null);
        PointerEntered += (_, _) => _cover.PointerIn();
        PointerExited += (_, _) => _cover.PointerOut();
        Following.Playback(this, Refresh);

        // Drag an album onto the queue.
        DragSources.Make(this, () =>
        {
            if (_row is not { } row) return null;
            _cover.PointerOut();
            return Segno.WinUI.Services.AppDrag.ForAlbum(row.Item);
        });
    }

    public ArtistAlbumRow? Row
    {
        get => _row;
        set
        {
            if (ReferenceEquals(value, _row)) return;
            _row = value;
            if (value is null) return;
            _cover.Item = value.Item;
            _year.Text = value.Year;
            _title.Text = value.Item.Name;
            _line.Text = value.Line;
            ContextFlyout = Menus.ForAlbum(value.Item, showArtist: value.Item.ArtistId != value.Page.ArtistId);
            Refresh();
        }
    }

    private void Refresh()
    {
        if (_row is not { } row) return;
        _cover.Refresh();
        var mark = row.Item.Mark;
        _title.Foreground = Res.Brush(mark is null ? "TextFillColorPrimaryBrush" : "AlbumTextBrush");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(this,
            string.Join(", ", new[] { row.Item.Name, row.Year, mark?.Words, row.Item.UnfinishedWords }.Where(part => !string.IsNullOrEmpty(part))));
    }

}
