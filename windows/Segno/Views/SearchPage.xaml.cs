using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

public sealed partial class SearchPage : UserControl
{
    private bool _showing;

    public SearchPage(SearchPageViewModel page)
    {
        Page = page;
        InitializeComponent();
        PageSizing.Follow(this, Scroller, page);
        Scroller.ViewChanged += (_, _) => ReadMore();
        Results.SizeChanged += (_, _) => ReadMore();
        for (var i = 0; i < SearchPageViewModel.Tabs.Count; i++) TabBar.Items.Add(new SelectorBarItem { Text = SearchPageViewModel.Tabs[i], Tag = i });
        ShowTab();
        page.FromTop += () => Scroller.ChangeView(null, 0, null, disableAnimation: true);
        page.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(SearchPageViewModel.TabIndex)) ShowTab();
        };
    }

    public SearchPageViewModel Page { get; }

    private void ReadMore()
    {
        if (Scroller.VerticalOffset > Scroller.ScrollableHeight - 2 * Scroller.ViewportHeight) _ = Page.ReadMore();
    }

    private void ShowTab()
    {
        _showing = true;
        TabBar.SelectedItem = TabBar.Items[Page.TabIndex];
        // On All a heading comes first, with a margin of its own.
        Results.Margin = new Thickness(0, Page.TabIndex == 0 ? 0 : 8, 0, 0);
        _showing = false;
    }

    private void OnTabChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (!_showing && sender.SelectedItem is { Tag: int index }) Page.TabIndex = index;
    }
}
