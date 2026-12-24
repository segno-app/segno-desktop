using Segno.WinUI.Views;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;

namespace Segno.WinUI.Controls;

/// <summary>A page with nothing on it: a glyph in a soft circle, a heading and one line of help, as the empty queue has it.</summary>
public sealed partial class EmptyNotice : StackPanel
{
    private readonly FontIcon _glyph = new() { FontSize = 36, Foreground = Res.Brush("InkSoftBrush") };
    private readonly TextBlock _heading = new()
    {
        FontSize = 16, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center,
        TextAlignment = TextAlignment.Center, TextWrapping = TextWrapping.Wrap,
    };
    private readonly TextBlock _help = new()
    {
        Style = Res.Style("Secondary"), HorizontalAlignment = HorizontalAlignment.Center, TextAlignment = TextAlignment.Center, TextWrapping = TextWrapping.Wrap,
    };

    public EmptyNotice()
    {
        Spacing = 6;
        MaxWidth = 480;
        HorizontalAlignment = HorizontalAlignment.Center;
        Children.Add(new Grid
        {
            Width = 72, Height = 72, Margin = new Thickness(0, 0, 0, 10), HorizontalAlignment = HorizontalAlignment.Center,
            Children = { new Ellipse { Fill = Res.Brush("LineSoftBrush") }, _glyph },
        });
        Children.Add(_heading);
        Children.Add(_help);
    }

    public string Glyph { set => _glyph.Glyph = value; }
    public string Heading { set => _heading.Text = value; }
    public string Help { set => _help.Text = value; }
}
