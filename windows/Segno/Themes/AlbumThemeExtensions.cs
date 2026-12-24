using Segno.Client;
using Windows.UI;

namespace Segno.WinUI.Themes;

public static class AlbumThemeExtensions
{
    /// <summary>The core's palette as the window's theme; nothing of it is derived here (strengths: <see cref="AlbumTint"/>).</summary>
    public static AlbumTheme ToTheme(this Palette palette) => new(
        Of(palette.Raw), Of(palette.Text), Of(palette.OnAccent), Of(palette.Backdrop), palette.Strength);

    private static Color Of(uint rgb) => Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
}
