using Segno.WinUI.Services;
using Microsoft.UI.Xaml;

namespace Segno.WinUI.Views;

public static class Following
{
    /// <summary>Runs <paramref name="update"/> when <paramref name="element"/> comes on screen and, while it is there, at
    /// every change of what plays: its playing mark never goes stale, and nothing else is built again.</summary>
    public static void Playback(FrameworkElement element, Action update)
    {
        Action? stop = null;
        element.Loaded += (_, _) =>
        {
            stop?.Invoke();
            if (AppServices.Current?.Music is not { } music) return;
            music.Changed += update;
            stop = () => music.Changed -= update;
            update();
        };
        element.Unloaded += (_, _) =>
        {
            stop?.Invoke();
            stop = null;
        };
    }
}
