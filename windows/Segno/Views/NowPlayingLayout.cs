namespace Segno.WinUI.Views;

/// <summary>
/// Now Playing's geometry from the page's size only (the window under the title bar), as on the
/// Mac: the player column is the cover's width with a block of one height under the
/// cover; Up Next takes the rest up to 440, 64 from the player, and the two are centred together with at least 40
/// around them. The width decides whether Up Next shows: a short window limits the cover the same with or without it.
/// At the app's smallest window (900 × 640, a page of 900 × 592) the cover is 328 beside an Up Next of 428.
/// </summary>
public sealed record NowPlayingLayout
{
    public const double Margin = 40;
    /// <summary>Between the player and Up Next.</summary>
    public const double Gap = 64;
    public const double MinimumCover = 220;
    /// <summary>The narrowest cover beside Up Next, so the title and the credit never get squeezed; narrower, Up Next
    /// goes and the player alone takes a bigger cover.</summary>
    public const double MinimumSplitCover = 360;
    public const double MaximumCover = 600;
    public const double MinimumPanel = 320;
    /// <summary>A wider list only opens a river before the durations.</summary>
    public const double MaximumPanel = 440;
    /// <summary>The lines grow with Windows' text size.</summary>
    public static readonly double Title = Math.Ceiling(31 * TextGrowth.Of(26));
    public static readonly double Credit = Math.Ceiling(21 * TextGrowth.Of(17));
    public static readonly double Times = Math.Ceiling(14 * TextGrowth.Of(12));
    /// <summary>16 · title 31 · 4 · credit 21 · 19 · rail 4 · 5 · times 14 · 14 · transport 56 = 184 at the usual text size.</summary>
    public static readonly double UnderCover = 118 + Title + Credit + Times;

    public NowPlayingLayout(double width, double height)
    {
        var room = width - 2 * Margin - Gap - MinimumPanel;
        var tall = height - 2 * Margin - UnderCover;
        var splitCover = Math.Floor(Math.Min(Math.Min(tall, room), MaximumCover));
        if (room >= MinimumSplitCover && splitCover >= MinimumCover)
        {
            IsSplit = true;
            Cover = splitCover;
            Panel = Math.Floor(Math.Min(width - 2 * Margin - Gap - splitCover, MaximumPanel));
        }
        else
        {
            IsSplit = false;
            Cover = Math.Floor(Math.Min(Math.Max(Math.Min(width - 2 * Margin, tall), 180), 480));
            Panel = 0;
        }
    }

    /// <summary>Up Next beside the player; false: the player alone, centred.</summary>
    public bool IsSplit { get; }
    public double Cover { get; }
    public double Panel { get; }
}
