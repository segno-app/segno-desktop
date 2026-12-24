using Segno.WinUI.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;

namespace Segno.WinUI.Controls;

/// <summary>What <see cref="AlbumLine"/> shows; any of the three may be missing.</summary>
public sealed record AlbumFacts(string? Artist, string? Year, string? Length);

/// <summary>"Devin Townsend · 2021 · 39m". When it does not fit, the year goes first, then the end of the artist's name; the
/// length always stays whole.</summary>
public sealed partial class AlbumLine : Panel
{
    private readonly TextBlock _artist = Part();
    private readonly TextBlock _year = Part();
    private readonly TextBlock _length = Part();

    public AlbumLine()
    {
        _artist.TextTrimming = TextTrimming.CharacterEllipsis;
        Children.Add(_artist);
        Children.Add(_year);
        Children.Add(_length);
    }

    private AlbumFacts _facts = new(null, null, null);

    public AlbumFacts Facts
    {
        get => _facts;
        set
        {
            _facts = value;
            _artist.Text = value.Artist ?? "";
            _year.Text = After(value.Artist, value.Year);
            _length.Text = After(Formatting.Facts(value.Artist, value.Year), value.Length);
            InvalidateMeasure();
        }
    }

    /// <summary>Unset: Windows' secondary colour.</summary>
    public Brush? Foreground { get => (Brush?)GetValue(ForegroundProperty); set => SetValue(ForegroundProperty, value); }

    public static readonly DependencyProperty ForegroundProperty = DependencyProperty.Register(nameof(Foreground), typeof(Brush),
        typeof(AlbumLine), new PropertyMetadata(null, (line, e) =>
        {
            foreach (var part in ((AlbumLine)line).Children.OfType<TextBlock>())
            {
                if (e.NewValue is Brush brush) part.Foreground = brush;
                else part.ClearValue(TextBlock.ForegroundProperty);
            }
        }));

    private static TextBlock Part() => new() { Style = Views.Res.Style("Caption") };

    private static string After(string? before, string? fact) =>
        string.IsNullOrWhiteSpace(fact) ? "" : string.IsNullOrWhiteSpace(before) ? fact : " · " + fact;

    protected override Size MeasureOverride(Size available)
    {
        var all = new Size(double.PositiveInfinity, double.PositiveInfinity);
        _year.Visibility = Visibility.Visible;
        foreach (var part in Children) part.Measure(all);
        if (Sum(Children) > available.Width && _artist.Text.Length > 0)
        {
            _year.Visibility = Visibility.Collapsed;
            _year.Measure(all);
        }
        _artist.Measure(new Size(Math.Max(0, available.Width - _year.DesiredSize.Width - _length.DesiredSize.Width), double.PositiveInfinity));
        return new Size(Math.Min(available.Width, Sum(Children)), Children.Max(part => part.DesiredSize.Height));
    }

    protected override Size ArrangeOverride(Size final)
    {
        var x = 0.0;
        foreach (var part in Children)
        {
            part.Arrange(new Rect(x, 0, part.DesiredSize.Width, final.Height));
            x += part.DesiredSize.Width;
        }
        return final;
    }

    private static double Sum(UIElementCollection parts) => parts.Sum(part => part.DesiredSize.Width);
}
