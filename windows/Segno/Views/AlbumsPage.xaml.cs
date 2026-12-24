using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

public sealed partial class AlbumsPage : UserControl
{
    /// <summary>The least room between the last tab and the number of albums.</summary>
    private const double Apart = 16;

    public AlbumsPage(AlbumsPageViewModel page)
    {
        Page = page;
        InitializeComponent();
        PageSizing.Follow(this, Scroller, page);
        for (var i = 0; i < page.SortOptions.Count; i++)
            SortBar.Items.Add(new SelectorBarItem { Text = page.SortOptions[i].Title, Tag = i });
        SortBar.SelectedItem = SortBar.Items[page.SortIndex];
    }

    public AlbumsPageViewModel Page { get; }

    private void OnSortChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (sender.SelectedItem is { Tag: int index }) Page.SortIndex = index;
    }

    /// <summary>The number goes when it has no room beside the tabs. It stays in the layout, so that its width is known.</summary>
    private void OnHeadChanged(object sender, SizeChangedEventArgs args)
    {
        var room = ((FrameworkElement)SortBar.Parent).ActualWidth;
        Count.Opacity = SortBar.ActualWidth + Apart + Count.ActualWidth <= room ? 1 : 0;
    }
}
