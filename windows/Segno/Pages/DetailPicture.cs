namespace Segno.WinUI.Pages;

/// <summary>
/// The picture column of the Album and Artist pages: one rule, so for the same window the album cover and the
/// artist photo are the same size in the same place and the cover flight between the pages does not jump: 0.42 of the page,
/// 200 to 400, as long as 290 of the height and 340 of the width stay free for the rest, in steps of 8 so a live resize
/// relays the page out only when a step is crossed. 36 between the picture and the list.
/// </summary>
public static class DetailPicture
{
    public const double Min = 200, Max = 400, Step = 8, Share = 0.42, Below = 290, ColumnGap = 36, Beside = 340;

    /// <summary>A playlist's picture, the same at every page size.</summary>
    public const double Playlist = 232;

    /// <summary>The size for the pages as they are now: a new detail page starts from it, so its first frame is already right.</summary>
    public static double Last { get; private set; } = Min;

    /// <summary>The picture size for a page this wide (between the page margins) and this tall.</summary>
    public static double Size(double pageWidth, double pageHeight)
    {
        var exact = Math.Clamp(Math.Min(Math.Min(Share * pageWidth, pageHeight - Below), pageWidth - ColumnGap - Beside), Min, Max);
        var size = exact == Max ? exact : Math.Max(Math.Floor(exact / Step) * Step, Min);
        Last = size;
        return size;
    }
}
