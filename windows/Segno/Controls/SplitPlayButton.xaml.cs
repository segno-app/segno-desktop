using System.Windows.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Controls;

/// <summary>Play and its chevron, as the header views of an album, an artist and a playlist show it.</summary>
public sealed partial class SplitPlayButton : UserControl
{
    private Action? _stop;
    private bool _pressedHere;

    public SplitPlayButton()
    {
        InitializeComponent();
        // The Enter that opened the page can still be down when the keyboard arrives here: only a press that began here counts.
        Play.PreviewKeyDown += (_, e) =>
        {
            if (!e.KeyStatus.WasKeyDown) _pressedHere = true;
            else if (!_pressedHere) e.Handled = true;
        };
        Play.PreviewKeyUp += (_, e) =>
        {
            if (!_pressedHere) e.Handled = true;
            _pressedHere = false;
        };
        Play.LostFocus += (_, _) => _pressedHere = false;
        IsEnabledChanged += (_, _) => PaintChevron();
        Loaded += (_, _) =>
        {
            _stop?.Invoke();
            // High contrast brings another brush.
            var ink = Ink;
            var token = ink.RegisterPropertyChangedCallback(SolidColorBrush.ColorProperty, (_, _) => PaintChevron());
            _stop = () => ink.UnregisterPropertyChangedCallback(SolidColorBrush.ColorProperty, token);
            PaintChevron();
        };
        Unloaded += (_, _) =>
        {
            _stop?.Invoke();
            _stop = null;
        };
    }

    private static SolidColorBrush Ink => (SolidColorBrush)Application.Current.Resources["AlbumOnAccentBrush"];

    /// <summary>Windows' animated chevron takes the colour a brush has when it gets the brush, and misses it when that
    /// brush changes its colour with the album.</summary>
    private void PaintChevron()
    {
        if (Chevron(Play) is { } chevron)
            chevron.Foreground = IsEnabled ? new SolidColorBrush(Ink.Color) : Views.Res.Brush("TextFillColorDisabledBrush");
    }

    private static AnimatedIcon? Chevron(DependencyObject parent)
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var child = VisualTreeHelper.GetChild(parent, i);
            if ((child as AnimatedIcon ?? Chevron(child)) is { } found) return found;
        }
        return null;
    }

    public string Glyph { set => Icon.Glyph = value; }
    public string Label
    {
        set
        {
            _label = value;
            ShowWords();
            AutomationProperties.SetName(Play, value);
        }
    }

    private string _label = "";

    /// <summary>Without room, "Resume song 12" says "Resume"; a screen reader still says all of it.</summary>
    internal bool LeavesOutSong
    {
        get;
        set
        {
            if (value == field) return;
            field = value;
            ShowWords();
        }
    }

    /// <summary>The keyboard on Play, shown as such. False while it is off or not laid out yet.</summary>
    public bool FocusPlay() => IsEnabled && Play.Focus(FocusState.Keyboard);

    private void ShowWords() => Text.Text = LeavesOutSong && _label.StartsWith("Resume ", StringComparison.Ordinal) ? "Resume" : _label;

    /// <summary>The widest words it can have, for <see cref="WidestWidth"/>; the longest string need not be the widest.</summary>
    public string[] Widest
    {
        private get;
        set
        {
            if (field is not null && value.AsSpan().SequenceEqual(field)) return;
            field = value;
            (Parent as UIElement)?.InvalidateMeasure();
        }
    } = [];

    /// <summary>Its width with the widest of its words, once it is measured.</summary>
    internal double WidestWidth => DesiredSize.Width - Text.DesiredSize.Width + Widest.Select(WidthOf).Append(Text.DesiredSize.Width).Max();

    private double WidthOf(string words)
    {
        var text = new TextBlock { Text = words, FontFamily = Text.FontFamily, FontSize = Text.FontSize, FontWeight = Text.FontWeight };
        text.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
        return text.DesiredSize.Width;
    }

    public ICommand Command { set => Play.Command = value; }
    public FlyoutBase Menu { set => Play.Flyout = value; }
}
