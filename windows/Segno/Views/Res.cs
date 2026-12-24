using System.Globalization;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Views;

/// <summary>The app's brushes and styles by key, for the views that are built in code.</summary>
internal static class Res
{
    public static Brush Brush(string key) => (Brush)Application.Current.Resources[key];
    public static Style Style(string key) => (Style)Application.Current.Resources[key];

    /// <summary>A section heading with how many there are, in grey: "Albums 14".</summary>
    public static TextBlock CountedTitle(string title, int count)
    {
        var text = new TextBlock { Style = Style("SectionTitle"), VerticalAlignment = VerticalAlignment.Center };
        text.Inlines.Add(new Run { Text = title });
        text.Inlines.Add(new Run
        {
            Text = "  " + count.ToString("N0", CultureInfo.InvariantCulture), FontWeight = FontWeights.Normal, Foreground = Brush("TextFillColorTertiaryBrush"),
        });
        return text;
    }
}
