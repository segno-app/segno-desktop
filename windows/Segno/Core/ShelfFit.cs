namespace Segno.Core;

/// <summary>
/// How a shelf fills its width: the gaps stay, and the covers are as much smaller or larger than wished as it takes. In
/// whole pixels, so the gaps take the last few.
/// </summary>
public static class ShelfFit
{
    /// <summary>The number of covers that comes closest to the wished size, and the spacing that ends the last one at the
    /// right edge.</summary>
    public static (int Count, double Size, double Spacing) Row(double width, double tile, double gap)
    {
        var count = Count((width + gap) / (tile + gap));
        var size = Math.Max(1, Math.Floor((width - (count - 1) * gap) / count));
        return (count, size, count > 1 ? (width - count * size) / (count - 1) : gap);
    }

    /// <summary>
    /// A large cover, and beside it, <paramref name="between"/> away, a heading of <paramref name="heading"/> over two rows that
    /// end level with it. Each sizes the other: large = heading + 2 × size + gap, and count × size + (count − 1) × gap
    /// fill what it leaves. One equation for both, so that the rows end at the right edge at every width.
    /// </summary>
    public static (int Count, double Size, double Spacing, double Large) BesideLarge(
        double width, double between, double heading, double tile, double gap)
    {
        var free = width - between - heading;
        var count = Count((free - 2 * tile) / (tile + gap));
        var size = Math.Max(1, Math.Floor((free - count * gap) / (count + 2)));
        var large = heading + 2 * size + gap;
        return (count, size, count > 1 ? (width - between - large - count * size) / (count - 1) : gap, large);
    }

    private static int Count(double fits) => Math.Max(1, (int)Math.Round(fits));
}
