using Segno.WinUI.Pages;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

public sealed partial class ArtistsPage : UserControl
{
    public ArtistsPage(ArtistsPageViewModel page)
    {
        Page = page;
        InitializeComponent();
        PageSizing.Follow(this, Scroller, page);
    }

    public ArtistsPageViewModel Page { get; }
}
