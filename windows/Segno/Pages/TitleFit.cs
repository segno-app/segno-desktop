using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;

namespace Segno.WinUI.Pages;

/// <summary>A detail page title: one line at the largest size from <c>max</c> down to <c>min</c> that fits, else two lines at <c>min</c>.</summary>
public static class TitleFit
{
    private static readonly FontFamily Face = new("Segoe UI Variable Display");

    public static double Size(string text, double width, double max = 40, double min = 28)
    {
        for (var size = max; size > min; size -= 2)
        {
            if (Measure(text, size, double.PositiveInfinity).Width <= width) return size;
        }
        return min;
    }

    private static Size Measure(string text, double size, double width)
    {
        var block = new TextBlock
        {
            Text = text, FontFamily = Face, FontSize = size, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            TextWrapping = double.IsInfinity(width) ? Microsoft.UI.Xaml.TextWrapping.NoWrap : Microsoft.UI.Xaml.TextWrapping.Wrap,
        };
        block.Measure(new Size(width, double.PositiveInfinity));
        return block.DesiredSize;
    }
}
