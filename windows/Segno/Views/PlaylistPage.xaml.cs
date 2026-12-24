using Segno.WinUI.Pages;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

public sealed partial class PlaylistPage : UserControl
{
    public PlaylistPage(PlaylistPageViewModel page)
    {
        Page = page;
        InitializeComponent();
        PageSizing.Follow(this, Scroller, page);
        DragSources.Make(Picture, page.Drag);
        page.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(PlaylistPageViewModel.CoverId)) Frame();
        };
        Frame();
    }

    /// <summary>A collage stands as it is, without corners and shadow.</summary>
    private void Frame()
    {
        if (!Segno.Core.Records.IsCollage(Page.CoverId)) return;
        Picture.CornerRadius = new Microsoft.UI.Xaml.CornerRadius(0);
        Picture.Shadow = null;
    }

    public PlaylistPageViewModel Page { get; }
}
