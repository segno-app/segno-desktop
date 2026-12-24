using Segno.WinUI.Pages;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

public sealed partial class ArtistPage : UserControl
{
    public ArtistPage(ArtistPageViewModel page)
    {
        Page = page;
        InitializeComponent();
        PageSizing.Follow(this, null, page);
        DetailScrolling.Attach(this, Scroller, Body, List, Fade, page);
        DragSources.Make(Photo, page.Drag);
        ApplyPhoto();
        Photo.Loaded += (_, _) => PageTransitions.LandCover(Photo);
        page.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(ArtistPageViewModel.PhotoSize)) ApplyPhoto();
        };
    }

    public ArtistPageViewModel Page { get; }


    /// <summary>The picture column and the photo in one pass, from the page's size (steps of 8).</summary>
    private void ApplyPhoto()
    {
        PhotoColumn.Width = new Microsoft.UI.Xaml.GridLength(Page.PhotoSize);
        Photo.Width = Photo.Height = Page.PhotoSize;
    }
}
