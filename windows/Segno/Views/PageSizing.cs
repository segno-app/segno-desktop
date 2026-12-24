using Segno.WinUI.Navigation;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>A page view tells its view model its size (the page lays out for it) and keeps its scroll offset for Back.</summary>
public static class PageSizing
{
    public static void Follow(FrameworkElement view, ScrollViewer? scroller, PageViewModel page)
    {
        view.SizeChanged += (_, e) =>
        {
            if (page is LibraryPage library) library.SetSize(e.NewSize.Width, e.NewSize.Height);
        };
        if (scroller is null) return;
        scroller.ViewChanged += (_, _) => page.ScrollOffset = scroller.VerticalOffset;
        view.Loaded += (_, _) =>
        {
            if (page.ScrollOffset > 0) scroller.ChangeView(null, page.ScrollOffset, null, disableAnimation: true);
        };
    }
}
