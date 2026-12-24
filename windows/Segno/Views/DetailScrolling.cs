using Segno.WinUI.Navigation;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Segno.WinUI.Views;

/// <summary>
/// The Album and Artist pages scroll like the Mac's: the picture column and the header
/// (title, Play, Shuffle) stay put and only the list under them scrolls, with a soft fade at its top edge once it has
/// scrolled. The wheel scrolls the list wherever the pointer is. When the page is too short for that (a window under
/// about 560 tall), the whole page scrolls as one instead.
/// </summary>
public static class DetailScrolling
{
    /// <summary>The page height below which the whole page scrolls: a 560 window less the title bar and player bar.</summary>
    public const double PinnedMinimum = 456;

    public static void Attach(FrameworkElement view, ScrollViewer page, FrameworkElement content, ScrollViewer list,
        UIElement fade, PageViewModel model)
    {
        var pinned = true;

        void Apply(double height)
        {
            var pin = height >= PinnedMinimum;
            if (pin == pinned && (!pin || Math.Abs(content.Height - height) < 0.5)) return;
            pinned = pin;
            if (pin)
            {
                page.ChangeView(null, 0, null, disableAnimation: true);
                page.VerticalScrollMode = ScrollMode.Disabled;
                page.VerticalScrollBarVisibility = ScrollBarVisibility.Disabled;
                content.Height = height;
                list.VerticalScrollMode = ScrollMode.Enabled;
                list.VerticalScrollBarVisibility = ScrollBarVisibility.Auto;
            }
            else
            {
                list.ChangeView(null, 0, null, disableAnimation: true);
                list.VerticalScrollMode = ScrollMode.Disabled;
                list.VerticalScrollBarVisibility = ScrollBarVisibility.Disabled;
                content.Height = double.NaN;
                page.VerticalScrollMode = ScrollMode.Enabled;
                page.VerticalScrollBarVisibility = ScrollBarVisibility.Auto;
            }
            UpdateFade();
        }

        void UpdateFade() => fade.Visibility = pinned && list.VerticalOffset > 0.5 ? Visibility.Visible : Visibility.Collapsed;

        pinned = false;
        page.SizeChanged += (_, e) => Apply(e.NewSize.Height);
        list.ViewChanged += (_, _) =>
        {
            UpdateFade();
            if (pinned) model.ScrollOffset = list.VerticalOffset;
        };
        page.ViewChanged += (_, _) => { if (!pinned) model.ScrollOffset = page.VerticalOffset; };

        // The wheel over the picture column or the header scrolls the list (the list handles its own wheel itself).
        view.AddHandler(UIElement.PointerWheelChangedEvent, new PointerEventHandler((_, e) =>
        {
            if (!pinned || e.Handled) return;
            var delta = e.GetCurrentPoint(view).Properties.MouseWheelDelta;
            list.ChangeView(null, Math.Max(0, list.VerticalOffset - delta), null);
            e.Handled = true;
        }), false);

        view.Loaded += (_, _) =>
        {
            if (model.ScrollOffset <= 0) return;
            (pinned ? list : page).ChangeView(null, model.ScrollOffset, null, disableAnimation: true);
        };
    }
}
