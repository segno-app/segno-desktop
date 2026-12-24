using System.Runtime.CompilerServices;
using Segno.WinUI.Navigation;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>The view of each page view model, made once per page so Back finds it as it was.</summary>
public static class PageViews
{
    private static readonly ConditionalWeakTable<PageViewModel, UIElement> Made = new();

    public static UIElement For(PageViewModel page) => Made.GetValue(page, Make);

    private static UIElement Make(PageViewModel page) => page switch
    {
        Pages.HomePageViewModel home => new HomePage(home),
        Pages.AlbumsPageViewModel albums => new AlbumsPage(albums),
        Pages.ArtistsPageViewModel artists => new ArtistsPage(artists),
        Pages.AlbumPageViewModel album => new AlbumPage(album),
        Pages.ArtistPageViewModel artist => new ArtistPage(artist),
        Pages.PlaylistPageViewModel playlist => new PlaylistPage(playlist),
        Pages.SearchPageViewModel search => new SearchPage(search),
        Pages.SettingsPageViewModel settings => new SettingsPage(settings),
        _ => new TextBlock { Text = page.Title, Margin = new Thickness(24, 16, 24, 0), Style = Res.Style("PageTitle") },
    };
}
