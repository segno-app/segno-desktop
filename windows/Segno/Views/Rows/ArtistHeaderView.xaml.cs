using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views.Rows;

public sealed partial class ArtistHeaderView : UserControl
{
    public ArtistHeaderView() => InitializeComponent();

    public static readonly DependencyProperty PageProperty = DependencyProperty.Register(nameof(Page), typeof(ArtistPageViewModel),
        typeof(ArtistHeaderView), new PropertyMetadata(null, (d, _) => ((ArtistHeaderView)d).Bindings.Update()));

    public ArtistPageViewModel? Page { get => (ArtistPageViewModel?)GetValue(PageProperty); set => SetValue(PageProperty, value); }
}
