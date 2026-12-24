using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace Segno.WinUI.Controls;

/// <summary>Shuffle beside Play: its words go when there is no room for them, and stay for the tooltip and a screen reader.</summary>
public sealed partial class ShuffleButton : Button
{
    private readonly TextBlock _words = new() { Text = "Shuffle", Margin = new Thickness(8, 0, 0, 0) };

    public ShuffleButton()
    {
        Style = Views.Res.Style("DefaultButtonStyle");
        MinHeight = 32;
        Padding = new Thickness(12, 0, 12, 0);
        VerticalAlignment = VerticalAlignment.Stretch;
        var content = new StackPanel { Orientation = Orientation.Horizontal };
        content.Children.Add(new FontIcon { Glyph = "\uE8B1", FontSize = 14 });
        content.Children.Add(_words);
        Content = content;
        AutomationProperties.SetName(this, "Shuffle");
    }

    internal bool ShowsWords
    {
        get => _words.Visibility == Visibility.Visible;
        set
        {
            if (value == ShowsWords) return;
            _words.Visibility = value ? Visibility.Visible : Visibility.Collapsed;
            ToolTipService.SetToolTip(this, value ? null : "Shuffle");
        }
    }
}

/// <summary>Play, Shuffle, a "…" button on some pages, and the stars. When they do not fit side by side, the stars stand on a line
/// of their own at the top; when Play and Shuffle still do not fit, Shuffle shows its icon only, and then Play leaves out the number of the song.
/// The widest words Play can have decide, so nothing moves when the music starts or pauses.</summary>
public sealed partial class PlayRow : Panel
{
    private const double Gap = 8;
    private const double LineGap = 6;

    private bool _starsAbove;

    /// <summary>Between the line above and the buttons.</summary>
    public double ButtonsGap { get; set; }

    private SplitPlayButton? Play => Children.OfType<SplitPlayButton>().FirstOrDefault();
    private ShuffleButton? Shuffle => Children.OfType<ShuffleButton>().FirstOrDefault();
    private Button? More => Children.OfType<Button>().FirstOrDefault(button => button is not ShuffleButton && button.Visibility == Visibility.Visible);
    private RatingControl? Stars => Children.OfType<RatingControl>().FirstOrDefault();

    protected override Size MeasureOverride(Size available)
    {
        if (Play is not { } play || Shuffle is not { } shuffle) return default;
        var all = new Size(double.PositiveInfinity, double.PositiveInfinity);
        play.Measure(all);
        shuffle.ShowsWords = true;
        shuffle.Measure(all);
        Stars?.Measure(all);
        More?.Measure(all);
        var rest = More is { } more ? Gap + more.DesiredSize.Width : 0;
        var buttons = play.WidestWidth + Gap + shuffle.DesiredSize.Width + rest;
        _starsAbove = Stars is { } stars && buttons + Gap + stars.DesiredSize.Width > available.Width;
        if (buttons > available.Width)
        {
            shuffle.ShowsWords = false;
            shuffle.Measure(all);
        }
        play.LeavesOutSong = play.WidestWidth + Gap + shuffle.DesiredSize.Width + rest > available.Width;
        play.Measure(new Size(Math.Max(0, available.Width - Gap - shuffle.DesiredSize.Width - rest), double.PositiveInfinity));
        var width = play.DesiredSize.Width + Gap + shuffle.DesiredSize.Width + rest;
        if (Stars is { } beside && !_starsAbove) width += Gap + beside.DesiredSize.Width;
        return new Size(double.IsInfinity(available.Width) ? width : available.Width, Top + ButtonsHeight);
    }

    /// <summary>Where the buttons begin.</summary>
    private double Top => ButtonsGap + (_starsAbove ? LineGap + Stars!.DesiredSize.Height : 0);

    private double ButtonsHeight => Math.Max(Math.Max(Play!.DesiredSize.Height, Shuffle!.DesiredSize.Height),
        _starsAbove ? 0 : Stars?.DesiredSize.Height ?? 0);

    protected override Size ArrangeOverride(Size final)
    {
        if (Play is not { } play || Shuffle is not { } shuffle) return final;
        var (top, height) = (Top, ButtonsHeight);
        if (Stars is { } stars)
        {
            var size = stars.DesiredSize;
            stars.Arrange(_starsAbove
                ? new Rect(0, LineGap, size.Width, size.Height)
                : new Rect(final.Width - size.Width, top + (height - size.Height) / 2, size.Width, size.Height));
        }
        // Both as tall as the taller one, also with larger text.
        var tall = Math.Max(play.DesiredSize.Height, shuffle.DesiredSize.Height);
        var y = top + (height - tall) / 2;
        play.Arrange(new Rect(0, y, play.DesiredSize.Width, tall));
        shuffle.Arrange(new Rect(play.DesiredSize.Width + Gap, y, shuffle.DesiredSize.Width, tall));
        if (More is { } more)
            more.Arrange(new Rect(play.DesiredSize.Width + Gap + shuffle.DesiredSize.Width + Gap, y, more.DesiredSize.Width, tall));
        return final;
    }
}
