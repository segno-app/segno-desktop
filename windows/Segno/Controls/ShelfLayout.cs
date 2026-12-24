using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace Segno.WinUI.Controls;

/// <summary>
/// A shelf's covers in a fixed number of columns: the first starts at the left edge and the last ends at the right one, at
/// every scale. (UniformGridLayout counts the columns itself from rounded sizes, and at 125 % it is one short.)
/// </summary>
public sealed partial class ShelfLayout : NonVirtualizingLayout
{
    private int _columns = 1;
    private int _rows = 1;
    private double _rowGap;

    public int Columns { get => _columns; set => Change(ref _columns, Math.Max(1, value)); }

    /// <summary>The height is kept for so many rows, also when there are fewer covers.</summary>
    public int Rows { get => _rows; set => Change(ref _rows, Math.Max(1, value)); }

    public double RowGap
    {
        get => _rowGap;
        set
        {
            if (_rowGap == value) return;
            _rowGap = value;
            InvalidateMeasure();
        }
    }

    private void Change(ref int field, int value)
    {
        if (field == value) return;
        field = value;
        InvalidateMeasure();
    }

    protected override Size MeasureOverride(NonVirtualizingLayoutContext context, Size availableSize)
    {
        var (width, height) = (0.0, 0.0);
        foreach (var child in context.Children)
        {
            child.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            width = Math.Max(width, child.DesiredSize.Width);
            height = Math.Max(height, child.DesiredSize.Height);
        }
        if (context.Children.Count == 0) return new Size(0, 0);
        var rows = Math.Max(Rows, (context.Children.Count + Columns - 1) / Columns);
        return new Size(double.IsFinite(availableSize.Width) ? availableSize.Width : width * Columns, rows * (height + RowGap) - RowGap);
    }

    protected override Size ArrangeOverride(NonVirtualizingLayoutContext context, Size finalSize)
    {
        var scale = context.Children.FirstOrDefault()?.XamlRoot?.RasterizationScale ?? 1;
        var height = context.Children.Select(child => child.DesiredSize.Height).DefaultIfEmpty().Max();
        for (var i = 0; i < context.Children.Count; i++)
        {
            var child = context.Children[i];
            var size = child.DesiredSize;
            var step = Columns > 1 ? (finalSize.Width - size.Width) / (Columns - 1) : 0;
            // On whole pixels of the screen, so the covers stay sharp and the gaps even.
            child.Arrange(new Rect(Math.Round(i % Columns * step * scale) / scale, i / Columns * (height + RowGap), size.Width, size.Height));
        }
        return finalSize;
    }
}
