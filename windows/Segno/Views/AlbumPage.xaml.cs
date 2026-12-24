using Segno.WinUI.Pages;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

public sealed partial class AlbumPage : UserControl
{
    public AlbumPage(AlbumPageViewModel page)
    {
        Page = page;
        InitializeComponent();
        PageSizing.Follow(this, null, page);
        DetailScrolling.Attach(this, Scroller, Body, List, Fade, page);
        DragSources.Make(CoverPicture, page.Drag);
        ApplyCover();
        HeaderCover.Loaded += (_, _) => PageTransitions.LandCover(HeaderCover);
        page.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(AlbumPageViewModel.CoverSize)) ApplyCover();
        };
    }

    public AlbumPageViewModel Page { get; }

    /// <summary>The picture column and the cover in one pass, from the page's size (steps of 8).</summary>
    private void ApplyCover()
    {
        CoverColumn.Width = new Microsoft.UI.Xaml.GridLength(Page.CoverSize);
        HeaderCover.Width = HeaderCover.Height = Page.CoverSize;
    }
}
