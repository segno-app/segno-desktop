using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Segno.WinUI.Views.Rows;

public sealed partial class PlaylistHeaderView : UserControl
{
    public PlaylistHeaderView() => InitializeComponent();

    public static readonly DependencyProperty PageProperty = DependencyProperty.Register(nameof(Page), typeof(PlaylistPageViewModel),
        typeof(PlaylistHeaderView), new PropertyMetadata(null, (d, _) => ((PlaylistHeaderView)d).Bindings.Update()));

    public PlaylistPageViewModel? Page { get => (PlaylistPageViewModel?)GetValue(PageProperty); set => SetValue(PageProperty, value); }

    private void OnMore(object sender, RoutedEventArgs e)
    {
        if (Page is not { } page) return;
        var menu = Menus.ForPlaylist(page.Item);
        menu.Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft;
        menu.ShowAt((FrameworkElement)sender);
    }
}
