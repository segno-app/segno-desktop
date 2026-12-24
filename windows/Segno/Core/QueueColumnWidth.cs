using System.Globalization;

namespace Segno.Core;

/// <summary>
/// The queue column's width in DIPs. Until the person drags its edge it follows the window: 22 % of the window, between
/// 272 and 344 (so a 1280-wide window on a small display gets 282, a wide one the full 344). A dragged width is kept
/// across restarts. Either way the page keeps at least 55 % of the window, and the column stays between 260 and 520.
/// </summary>
public static class QueueColumnWidth
{
    public const double Minimum = 260, Maximum = 520;
    private const double DefaultShare = 0.22, DefaultMinimum = 272, DefaultMaximum = 344, MaximumShare = 0.45;

    public static double Default(double windowWidth) =>
        Math.Round(Math.Clamp(windowWidth * DefaultShare, DefaultMinimum, DefaultMaximum));

    /// <summary>The width to show for the saved choice (null: none yet) in a window this wide.</summary>
    public static double For(double? chosen, double windowWidth) => Fit(chosen ?? Default(windowWidth), windowWidth);

    public static double Fit(double width, double windowWidth)
    {
        var maximum = Math.Max(Minimum, Math.Min(Maximum, Math.Floor(windowWidth * MaximumShare)));
        return Math.Round(Math.Clamp(width, Minimum, maximum));
    }

    public static double? Parse(string? saved) =>
        double.TryParse(saved, NumberStyles.Float, CultureInfo.InvariantCulture, out var width) && width > 0 ? width : null;

    public static string Save(double width) => Math.Round(width).ToString(CultureInfo.InvariantCulture);
}
