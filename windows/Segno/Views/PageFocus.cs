using Segno.WinUI.Controls;
using Segno.WinUI.Navigation;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Views;

/// <summary>
/// Puts the keyboard into a page that was opened with it: on the page's own Play, or on its first control where there is
/// none. The page fills when Segno has answered; until then the keyboard waits on the player bar, and if the person takes it
/// elsewhere meanwhile, it stays there.
/// </summary>
internal sealed class PageFocus
{
    private static readonly TimeSpan Patience = TimeSpan.FromSeconds(5);
    private readonly ContentControl _host;
    private readonly bool _hasPlay;
    private readonly object? _from;
    private readonly long _since = System.Diagnostics.Stopwatch.GetTimestamp();

    public PageFocus(ContentControl host, PageViewModel page)
    {
        _host = host;
        _hasPlay = page is AlbumPageViewModel or ArtistPageViewModel or PlaylistPageViewModel;
        _from = Focused;
        _host.LayoutUpdated += OnLayout;
    }

    private object? Focused => _host.XamlRoot is { } root ? FocusManager.GetFocusedElement(root) : null;

    public void Stop() => _host.LayoutUpdated -= OnLayout;

    private void OnLayout(object? sender, object e)
    {
        if (!ReferenceEquals(Focused, _from) || System.Diagnostics.Stopwatch.GetElapsedTime(_since) > Patience || Take()) Stop();
    }

    private bool Take() => _hasPlay
        ? FindPlay(_host)?.FocusPlay() == true
        : (FocusManager.FindFirstFocusableElement(_host) as Control)?.Focus(FocusState.Keyboard) == true;

    private static SplitPlayButton? FindPlay(DependencyObject parent)
    {
        if (parent is SplitPlayButton play) return play;
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
            if (FindPlay(VisualTreeHelper.GetChild(parent, i)) is { } found) return found;
        return null;
    }
}
