using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

public static class Dialogs
{
    /// <summary>Shows a dialog over the whole window. Windows leaves the title bar's controls working: a click there would put
    /// the keyboard behind the dialog, where Esc no longer closes it.</summary>
    public static async Task<ContentDialogResult> ShowOverAsync(this ContentDialog dialog, XamlRoot root)
    {
        dialog.XamlRoot = root;
        var bar = (root.Content as FrameworkElement)?.FindName("AppTitleBar") as UIElement;
        if (bar is not null) bar.IsHitTestVisible = false;
        try
        {
            return await dialog.ShowAsync();
        }
        finally
        {
            if (bar is not null) bar.IsHitTestVisible = true;
        }
    }
}
