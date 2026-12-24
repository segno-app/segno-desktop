using System.Numerics;
using Segno.WinUI.Views;
using Microsoft.UI;
using Microsoft.UI.Composition;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Controls;

/// <summary>
/// Something wider than its place, which fades to clear at the edges where it is cut. XAML has no opacity mask: the
/// compositor draws the content once more through a gradient, and the content itself is only there for the pointer.
/// Without a fade it is a plain place, at no cost.
/// </summary>
public sealed partial class FadingEdges : Grid
{
    /// <summary>What the content may draw outside its place: the ring and the bar of a queue's cover.</summary>
    private const float Outside = 8;

    private readonly Canvas _place = new();
    private readonly double _start, _end;

    public FadingEdges(UIElement content, double width, double height, double fadesStart, double fadesEnd)
    {
        (Width, Height, _start, _end) = (width, height, fadesStart, fadesEnd);
        _place.Children.Add(content);
        Children.Add(_place);
        if (fadesStart > 0 || fadesEnd > 0) Fade();
    }

    private void Fade()
    {
        var size = new Vector2((float)Width + Outside, (float)Height + 2 * Outside);
        var content = ElementCompositionPreview.GetElementVisual(_place);
        var compositor = content.Compositor;

        var drawn = compositor.CreateVisualSurface();
        drawn.SourceVisual = content;
        drawn.SourceOffset = new Vector2(-Outside, -Outside);
        drawn.SourceSize = size;

        var gradient = compositor.CreateLinearGradientBrush();
        gradient.EndPoint = new Vector2(1, 0);
        // Only how opaque it is counts.
        var solid = ((SolidColorBrush)Res.Brush("InkBrush")).Color;
        void Stop(double at, bool clear) =>
            gradient.ColorStops.Add(compositor.CreateColorGradientStop((float)((at + Outside) / size.X), clear ? Colors.Transparent : solid));
        if (_start > 0) Stop(0, clear: true);
        Stop(_start, clear: false);
        Stop(Width - _end, clear: false);
        if (_end > 0) Stop(Width, clear: true);

        var mask = compositor.CreateMaskBrush();
        mask.Source = compositor.CreateSurfaceBrush(drawn);
        mask.Mask = gradient;
        var picture = compositor.CreateSpriteVisual();
        (picture.Brush, picture.Size, picture.Offset) = (mask, size, new Vector3(-Outside, -Outside, 0));

        // The surface draws it all the same; the pointer still finds it.
        var hidden = new Grid();
        Children.Remove(_place);
        hidden.Children.Add(_place);
        Children.Add(hidden);
        ElementCompositionPreview.GetElementVisual(hidden).Opacity = 0;
        var shown = new Border { IsHitTestVisible = false };
        Children.Add(shown);
        ElementCompositionPreview.SetElementChildVisual(shown, picture);
        Clip = new RectangleGeometry { Rect = new(-Outside, -Outside, Width + Outside, Height + 2 * Outside) };
    }
}
