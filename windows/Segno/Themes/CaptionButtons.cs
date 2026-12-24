using Microsoft.UI;
using Microsoft.UI.Windowing;
using Windows.UI;

namespace Segno.WinUI.Themes;

/// <summary>
/// The app is always dark, but the caption buttons (minimise, maximise, close) follow the Windows app mode: in Light
/// mode they would be black on the dark title bar. Their colours are set for every state, as Windows' own dark caption
/// buttons; with high contrast on they are Windows' own.
/// </summary>
internal static class CaptionButtons
{
    public static void Colour(AppWindowTitleBar bar)
    {
        Color? Own(Color colour) => HighContrast.On ? null : colour;
        bar.ButtonBackgroundColor = Own(Colors.Transparent);
        bar.ButtonInactiveBackgroundColor = Own(Colors.Transparent);
        bar.ButtonForegroundColor = Own(Colors.White);
        bar.ButtonInactiveForegroundColor = Own(Color.FromArgb(0xFF, 0x8A, 0x8A, 0x8A));
        bar.ButtonHoverForegroundColor = Own(Colors.White);
        bar.ButtonHoverBackgroundColor = Own(Color.FromArgb(0x15, 0xFF, 0xFF, 0xFF));
        bar.ButtonPressedForegroundColor = Own(Color.FromArgb(0xC8, 0xFF, 0xFF, 0xFF));
        bar.ButtonPressedBackgroundColor = Own(Color.FromArgb(0x0B, 0xFF, 0xFF, 0xFF));
    }
}
