namespace Segno.WinUI;

/// <summary>Segoe Fluent Icons code points. A wrong code point draws a wrong glyph silently.</summary>
public static class Glyph
{
    public const string Previous = "\uE892";
    public const string Next = "\uE893";
    public const string Pause = "\uF8AE";
    public const string Play = "\uF5B0";
    public const string MusicNote = "\uEC4F";
    public const string Cellphone = "\uE8EA";
    public const string Tablet = "\uE70A";
    public const string Desktop = "\uE7F4";
    public const string Laptop = "\uE7F8";
    public const string Car = "\uE804";
    public const string Globe = "\uE774";
    public const string Speakers = "\uE7F5";
    public const string Volume0 = "\uE992";
    public const string Volume3 = "\uE995";
    public const string Mute = "\uE74F";
    public const string Heart = "\uEB51";
    public const string Bolt = "\uE945";

    /// <summary>The font size at which a sign of the playing mark fits a disc of 16 or 20. The signs fill their boxes differently.</summary>
    public static double SizeIn(double disc, string glyph) => glyph switch
    {
        Laptop => disc < 20 ? 12 : 14,
        Tablet or Desktop or Car => disc < 20 ? 11 : 13,
        _ => disc < 20 ? 10 : 12,
    };
}

