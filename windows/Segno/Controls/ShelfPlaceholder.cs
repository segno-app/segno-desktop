using Segno.WinUI.Views;
using Segno.WinUI.Themes;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;

namespace Segno.WinUI.Controls;

/// <summary>Empty tiles where a shelf's covers will be, breathing slowly while the shelf loads.</summary>
public sealed partial class ShelfPlaceholder : Canvas
{
    private static readonly Brush Tile = Res.Brush("PlaceholderBrush");

    private Storyboard? _breath;

    public ShelfPlaceholder()
    {
        IsHitTestVisible = false;
        HorizontalAlignment = HorizontalAlignment.Left;
        VerticalAlignment = VerticalAlignment.Top;
        Loaded += (_, _) => Breathe();
        Unloaded += (_, _) => _breath?.Stop();
        // The shelf is there: nothing of this is needed again.
        RegisterPropertyChangedCallback(VisibilityProperty, (_, _) =>
        {
            if (Visibility == Visibility.Visible) return;
            _breath?.Stop();
            Children.Clear();
        });
    }

    /// <summary>The shelf's own sizes, so that nothing moves when the covers come. <paramref name="text"/>: the height of
    /// the lines under each cover.</summary>
    public void Set(int columns, int rows, double size, double gap, double rowGap, double text = 0)
    {
        while (Children.Count > columns * rows) Children.RemoveAt(Children.Count - 1);
        while (Children.Count < columns * rows) Children.Add(new Border { Background = Tile, CornerRadius = new CornerRadius(6) });
        for (var i = 0; i < Children.Count; i++)
        {
            var tile = (Border)Children[i];
            tile.Width = tile.Height = size;
            SetLeft(tile, i % columns * (size + gap));
            SetTop(tile, i / columns * (size + text + rowGap));
        }
        Width = columns * (size + gap) - gap;
        Height = rows * (size + text + rowGap) - rowGap;
    }

    private void Breathe()
    {
        if (!AlbumTint.Animates) return;
        var animation = new DoubleAnimation
        {
            From = 1, To = 0.45, Duration = TimeSpan.FromMilliseconds(900), AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever,
            BeginTime = TimeSpan.FromMilliseconds(300), EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
        };
        Storyboard.SetTarget(animation, this);
        Storyboard.SetTargetProperty(animation, "Opacity");
        _breath = new Storyboard { Children = { animation } };
        _breath.Begin();
    }
}
