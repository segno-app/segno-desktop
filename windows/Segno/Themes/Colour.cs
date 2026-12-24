using System.Globalization;
using Windows.UI;

namespace Segno.WinUI.Themes;

/// <summary>Small colour helpers: parse "#RRGGBB" / "#AARRGGBB", mix, set opacity.</summary>
public static class Colour
{
    public static Color Parse(string hex)
    {
        var s = hex.TrimStart('#');
        var v = uint.Parse(s, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return s.Length == 8
            ? Color.FromArgb((byte)(v >> 24), (byte)(v >> 16), (byte)(v >> 8), (byte)v)
            : Color.FromArgb(255, (byte)(v >> 16), (byte)(v >> 8), (byte)v);
    }

    /// <summary>From <paramref name="from"/> (t = 0) to <paramref name="to"/> (t = 1).</summary>
    public static Color Mix(Color from, Color to, double t)
    {
        t = Math.Clamp(t, 0, 1);
        byte Lerp(byte a, byte b) => (byte)Math.Round(a + (b - a) * t);
        return Color.FromArgb(Lerp(from.A, to.A), Lerp(from.R, to.R), Lerp(from.G, to.G), Lerp(from.B, to.B));
    }

    public static Color WithOpacity(Color c, double opacity) =>
        Color.FromArgb((byte)Math.Round(Math.Clamp(opacity, 0, 1) * 255), c.R, c.G, c.B);
}

/// <summary>
/// OKLCH steps of one colour: Segno's palette has no hover or pressed step yet, so the app derives them from
/// `raw` with the same hue and chroma and another lightness.
/// </summary>
public static class Oklch
{
    public static Color Lighten(Color c, double deltaL)
    {
        var (l, a, b) = ToOklab(c);
        return FromOklab(Math.Clamp(l + deltaL, 0, 1), a, b, c.A);
    }

    private static double ToLinear(byte v)
    {
        var s = v / 255.0;
        return s <= 0.04045 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4);
    }

    private static byte FromLinear(double v)
    {
        v = Math.Clamp(v, 0, 1);
        var s = v <= 0.0031308 ? v * 12.92 : 1.055 * Math.Pow(v, 1 / 2.4) - 0.055;
        return (byte)Math.Round(Math.Clamp(s, 0, 1) * 255);
    }

    private static (double L, double A, double B) ToOklab(Color c)
    {
        double r = ToLinear(c.R), g = ToLinear(c.G), b = ToLinear(c.B);
        var l = Math.Cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
        var m = Math.Cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
        var s = Math.Cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
        return (0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
                1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
                0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s);
    }

    private static Color FromOklab(double L, double A, double B, byte alpha)
    {
        var l = Math.Pow(L + 0.3963377774 * A + 0.2158037573 * B, 3);
        var m = Math.Pow(L - 0.1055613458 * A - 0.0638541728 * B, 3);
        var s = Math.Pow(L - 0.0894841775 * A - 1.2914855480 * B, 3);
        return Color.FromArgb(alpha,
            FromLinear(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
            FromLinear(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
            FromLinear(-0.0041960863 * l - 0.7034186168 * m + 1.7076147010 * s));
    }
}

/// <summary>Contrast as WCAG measures it.</summary>
public static class Contrast
{
    private static double Linear(byte channel)
    {
        var c = channel / 255.0;
        return c <= 0.04045 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
    }

    public static double Luminance(Color c) => 0.2126 * Linear(c.R) + 0.7152 * Linear(c.G) + 0.0722 * Linear(c.B);

    public static double Ratio(Color a, Color b)
    {
        double la = Luminance(a), lb = Luminance(b);
        return (Math.Max(la, lb) + 0.05) / (Math.Min(la, lb) + 0.05);
    }

    /// <summary>
    /// <paramref name="c"/> darkened in OKLCH (same hue and chroma) until white text on it reads at 4.5 : 1. WinUI draws
    /// selected text in a TextBox white whatever the highlight, so a pale album colour as the highlight would hide the text.
    /// </summary>
    public static Color ForWhiteText(Color c)
    {
        var white = Windows.UI.Color.FromArgb(255, 255, 255, 255);
        var shade = c;
        for (var step = 1; step <= 25 && Ratio(shade, white) < 4.5; step++) shade = Oklch.Lighten(c, -0.02 * step);
        return shade;
    }
}
