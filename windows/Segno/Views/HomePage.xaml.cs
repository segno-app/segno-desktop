using Segno.WinUI.Controls;
using Segno.WinUI.Navigation;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Views;

public sealed partial class HomePage : UserControl
{
    public HomePage(HomePageViewModel page)
    {
        Page = page;
        InitializeComponent();
        (_wallName, _bestName) = (new HoverName(WallName), new HoverName(BestName));
        PageSizing.Follow(this, Scroller, page);
        Body.SizeChanged += (_, e) => Page.ShelfWidth = e.NewSize.Width - Body.Padding.Left - Body.Padding.Right;
        page.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(HomePageViewModel.WallColumns) or nameof(HomePageViewModel.BestColumns)
                or nameof(HomePageViewModel.WallSize)) UpdateLayouts();
        };
        UpdateLayouts();
    }

    public HomePageViewModel Page { get; }

    /// <summary>
    /// Each shelf as many covers as fill it. The covers on screen take the new size in
    /// place: nothing is made again.
    /// </summary>
    private void UpdateLayouts()
    {
        WallLayout.Columns = Page.WallColumns;
        PlaylistLayout.Columns = Page.PlaylistColumns;
        NewLayout.Columns = Page.CardColumns;
        BestLayout.Columns = Page.BestColumns;
        Hero.CoverSize = Page.HeroSizeNow;
        if (Page.WallWaits)
        {
            HeroWaits.Set(1, 1, Page.HeroSizeNow, 0, 0);
            WallWaits.Set(Page.WallColumns, 2, Page.WallSize, Page.WallSpacing, HomePageViewModel.WallGap);
        }
        if (Page.NewWaits) NewWaits.Set(Page.CardColumns, 1, Page.CardSizeNow, Page.CardSpacing, 0, CardText);
        if (Page.BestWaits) BestWaits.Set(Page.BestColumns, 2, Page.BestSize, Page.BestSpacing, HomePageViewModel.BestGap);
        Resize(WallRepeater, Page.WallSize);
        Resize(NewRepeater, Page.CardSizeNow);
        Resize(BestRepeater, Page.BestSize);
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(PlaylistRepeater); i++)
            if (VisualTreeHelper.GetChild(PlaylistRepeater, i) is PlaylistCard card) card.Width = Page.PlaylistWidth;
    }

    /// <summary>The two lines under a card, as high as they come out.</summary>
    private const double CardText = 36;

    private static void Resize(ItemsRepeater repeater, double size)
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(repeater); i++)
            if (VisualTreeHelper.GetChild(repeater, i) is AlbumCard card) card.CoverSize = size;
    }

    private void OnTilePrepared(ItemsRepeater sender, ItemsRepeaterElementPreparedEventArgs args)
    {
        if (args.Element is PlaylistCard playlist) playlist.Width = Page.PlaylistWidth;
        if (args.Element is not AlbumCard card) return;
        card.CoverSize = sender == WallRepeater ? Page.WallSize : sender == NewRepeater ? Page.CardSizeNow : Page.BestSize;
    }

    private void OnWallHovered(AlbumCard card, bool on, bool atOnce)
    {
        if (on && card.Item is { } item) _wallName.Enter(card, item.RecentReadout(DateTimeOffset.Now), atOnce);
        else _wallName.Leave(card);
    }

    private void OnBestHovered(AlbumCard card, bool on, bool atOnce)
    {
        if (on && card.Item is { } item) _bestName.Enter(card, item.HighlightReadout, atOnce);
        else _bestName.Leave(card);
    }

    private readonly HoverName _wallName, _bestName;
}
