namespace Segno.WinUI.Themes;

/// <summary>
/// How strongly the album colour shows in the window: THE one place to tune it. Every album-coloured pixel the app
/// draws goes through these values (see <see cref="ThemeService"/>); nothing else mixes or dims album colours.
/// Segno supplies the colours themselves (contract §6.7: raw, text, onAccent, backdrop); opacities stay on the client.
///
/// The look: a near-black base, the page's album cover blurred over it, glows of the
/// album's backdrop colour, a vignette. The page's album (or the playing one where the page has none) colours
/// everything at once, the player bar included.
///
/// To tune: change a value here, rebuild, look. Each is 0 to 1 unless it says otherwise.
/// </summary>
public static class AlbumTint
{
    /// <summary>The window's base under everything (#090B0D).</summary>
    public const string Base = "#090B0D";

    /// <summary>The cover, blurred and slightly desaturated, over the base at this opacity.</summary>
    public const double WindowCover = 0.15;

    /// <summary>The cover's saturation in that layer.</summary>
    public const double WindowCoverSaturation = 0.78;

    /// <summary>The wide glow of the backdrop colour, times Segno's backdrop strength ...</summary>
    public const double WindowGlow = 0.34;

    /// <summary>... and the brighter core above it.</summary>
    public const double WindowGlowCore = 0.26;

    /// <summary>
    /// Controls in the album colour (play button, seek and volume bars, stars, the selection marker, toggles):
    /// 1 = Segno's `raw` as it is, 0 = a neutral grey instead.
    /// </summary>
    public const double Accent = 1.0;

    /// <summary>Hover and pressed steps of the accent: OKLCH lightness added to `raw` (same hue and chroma).</summary>
    public const double HoverLightness = 0.05;

    public const double PressedLightness = -0.06;

    /// <summary>
    /// Links and accent text (artist link, "Show all", the playing song): 1 = Segno's `text` colour as it is,
    /// 0 = white.
    /// </summary>
    public const double Links = 1.0;

    /// <summary>
    /// Changing album (as on the Mac): the new backdrop and every accent brush fade
    /// in together over this time, ease-in-out, starting with the page switch, not after it. Vignette and darkening stay.
    /// </summary>
    public static readonly TimeSpan Fade = TimeSpan.FromMilliseconds(350);

    /// <summary>While albums change quickly (DJ skips), the fade waits until one has stayed this long.</summary>
    public static readonly TimeSpan SettleQuick = TimeSpan.FromMilliseconds(400);

    /// <summary>Windows "Animation effects": off swaps colours at once.</summary>
    public static bool Animates => new Windows.UI.ViewManagement.UISettings().AnimationsEnabled;

    /// <summary>The fade's ease-in-out (cubic) for a progress of 0 to 1.</summary>
    public static double Ease(double t) => t < 0.5 ? 4 * t * t * t : 1 - Math.Pow(-2 * t + 2, 3) / 2;
}
