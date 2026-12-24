namespace Segno.WinUI.Views;

/// <summary>How much Windows' text size makes a line of text taller: 1 at 100 %. Windows lets small text grow more than large
/// text, by this formula (GetScaledFontSize in WinUI). Read at the start, as the text itself.</summary>
public static class TextGrowth
{
    private static readonly double Scale = new Windows.UI.ViewManagement.UISettings().TextScaleFactor;

    public static double Of(double fontSize) => 1 + Math.Max(18 - Math.E * Math.Log(fontSize), 0) * (Scale - 1) / fontSize;
}
