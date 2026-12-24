using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;

namespace Segno.WinUI.Controls;

/// <summary>
/// The DJ's mark, as on the Mac: a dot sending waves to both sides (the Mac app uses the SF Symbol
/// dot.radiowaves.left.and.right, which may not leave Apple's platforms, so it is drawn here). On a 16 grid: a 3.5 dot,
/// arcs of radius 4 and 7.2 over 90° each side, 1.5 strokes with round caps, so it sits with the Segoe Fluent glyphs.
/// </summary>
public static class DjIcon
{
    private const string Waves =
        "M5.17,5.17 A4,4 0 0 0 5.17,10.83 M10.83,5.17 A4,4 0 0 1 10.83,10.83 " +
        "M2.91,2.91 A7.2,7.2 0 0 0 2.91,13.09 M13.09,2.91 A7.2,7.2 0 0 1 13.09,13.09";

    public static FrameworkElement Create(Brush brush, double size = 16)
    {
        var canvas = new Grid { Width = 16, Height = 16 };
        canvas.Children.Add(new Ellipse
        {
            Width = 3.5, Height = 3.5, Fill = brush, HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        });
        canvas.Children.Add(new Microsoft.UI.Xaml.Shapes.Path
        {
            Data = (Geometry)Microsoft.UI.Xaml.Markup.XamlBindingHelper.ConvertValue(typeof(Geometry), Waves),
            Stroke = brush, StrokeThickness = 1.5, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
        });
        return new Viewbox { Width = size, Height = size, Child = canvas };
    }
}
