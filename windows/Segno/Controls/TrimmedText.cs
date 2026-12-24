using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Controls;

/// <summary>A tooltip with the whole text, only while the text is cut with dots: what can be read is not said twice.</summary>
public static class TrimmedText
{
    public static readonly DependencyProperty TipProperty = DependencyProperty.RegisterAttached(
        "Tip", typeof(string), typeof(TrimmedText), new PropertyMetadata(null, OnTipChanged));

    public static string? GetTip(TextBlock text) => (string?)text.GetValue(TipProperty);

    public static void SetTip(TextBlock text, string? tip) => text.SetValue(TipProperty, tip);

    private static void OnTipChanged(DependencyObject sender, DependencyPropertyChangedEventArgs e)
    {
        if (sender is not TextBlock text) return;
        if (e.OldValue is null) text.IsTextTrimmedChanged += (changed, _) => Show(changed);
        Show(text);
    }

    private static void Show(TextBlock text) => ToolTipService.SetToolTip(text, text.IsTextTrimmed ? GetTip(text) : null);
}
