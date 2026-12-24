using Segno.WinUI.Imaging;
using Segno.WinUI.Themes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.UI;
using Microsoft.UI.Xaml.Media.Imaging;
using System.Runtime.InteropServices.WindowsRuntime;

namespace Segno.WinUI.Views;

/// <summary>
/// The window behind every page: the app's near-black base, the
/// page's album cover blurred over it, two glows of the album's backdrop colour, a vignette and a darkening to the lower
/// right. Strengths: <see cref="AlbumTint"/>. A new album fades in on top of what is on screen, together
/// with the accent brushes (<see cref="ThemeService"/>). All of it is one opaque picture composed on the CPU (<see cref="Compose"/>).
/// </summary>
public sealed partial class WindowBackdrop : Grid
{
    private const int CoverCells = 8;

    private readonly WindowColour _colour;
    private (AlbumTheme Theme, Bitmap? Cover)? _shown;
    private readonly Grid _layers = new();
    private Storyboard? _fading;

    public WindowBackdrop(WindowColour colour)
    {
        _colour = colour;
        IsHitTestVisible = false;
        Children.Add(_layers);
        colour.Changed += Show;
        Show();
    }

    private void Show()
    {
        Background = Res.Brush("WindowBaseBrush");
        if (HighContrast.On)
        {
            _fading?.Stop();
            _fading = null;
            _layers.Children.Clear();
            _shown = null;
            return;
        }
        var wanted = _colour.Shown;
        if (_shown == wanted) return;
        _shown = wanted;
        var layers = Layers(wanted.Theme, wanted.Cover);
        _layers.Children.Add(layers);
        // A fade still running stays where it is: the half-faded layer becomes part of the old picture.
        _fading?.Pause();
        if (!_colour.Fades || _layers.Children.Count == 1)
        {
            DropBelow(layers);
            return;
        }
        layers.Opacity = 0;
        var fade = new DoubleAnimation
        {
            To = 1,
            Duration = AlbumTint.Fade,
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseInOut },
        };
        Storyboard.SetTarget(fade, layers);
        Storyboard.SetTargetProperty(fade, "Opacity");
        var story = new Storyboard { Children = { fade } };
        _fading = story;
        story.Completed += (_, _) =>
        {
            if (_fading == story) _fading = null;
            DropBelow(layers);
        };
        story.Begin();
    }

    /// <summary>Removes the layers under <paramref name="top"/>, once it covers them.</summary>
    private void DropBelow(UIElement top)
    {
        while (_layers.Children.Count > 0 && _layers.Children[0] != top) _layers.Children.RemoveAt(0);
    }

    private const int Cells = 256;

    /// <summary>
    /// The whole picture as one opaque bitmap, stretched over the window: base, the cover blurred (8 × 8 cells, a fifth
    /// larger than the window), the two glows, vignette and darkening, composed here. One opaque picture leaves the GPU
    /// nothing to blend: separate translucent layers of the window's size can show white shards where they overlap.
    /// </summary>
    private static Grid Layers(AlbumTheme theme, Bitmap? cover)
    {
        var grid = new Grid();
        grid.Children.Add(new Rectangle
        {
            Fill = new ImageBrush { ImageSource = Compose(theme, cover), Stretch = Stretch.Fill },
        });
        return grid;
    }

    private static WriteableBitmap Compose(AlbumTheme theme, Bitmap? cover)
    {
        var baseColour = Colour.Parse(AlbumTint.Base);
        var coverCells = cover?.BlurredColours(CoverCells, AlbumTint.WindowCoverSaturation);
        var strength = double.IsFinite(theme.BackdropStrength) ? Math.Clamp(theme.BackdropStrength, 0, 1) : 0;
        double gr = theme.BackdropColor.R / 255.0, gg = theme.BackdropColor.G / 255.0, gb = theme.BackdropColor.B / 255.0;
        var pixels = new byte[Cells * Cells * 4];
        for (var y = 0; y < Cells; y++)
        for (var x = 0; x < Cells; x++)
        {
            double u = (x + 0.5) / Cells, v = (y + 0.5) / Cells;
            double r = baseColour.R / 255.0, g = baseColour.G / 255.0, b = baseColour.B / 255.0;

            if (coverCells is not null)
            {
                var (cr, cg, cb) = Sample(coverCells, 0.5 + (u - 0.5) / 1.2, 0.5 + (v - 0.5) / 1.2);
                Over(ref r, ref g, ref b, cr, cg, cb, AlbumTint.WindowCover);
            }

            var outer = Distance(u, v, 0.34, 0.46, 0.46, 0.74);
            Over(ref r, ref g, ref b, gr, gg, gb, AlbumTint.WindowGlow * strength * Math.Max(0, 1 - outer));
            var core = Distance(u, v, 0.34, 0.36, 0.32, 0.52);
            var coreAlpha = core < 0.48
                ? AlbumTint.WindowGlowCore + (0.08 - AlbumTint.WindowGlowCore) * core / 0.48
                : 0.08 * Math.Max(0, 1 - (core - 0.48) / 0.52);
            Over(ref r, ref g, ref b, gr, gg, gb, coreAlpha * strength);

            // Vignette: clear in the middle, 48 % black at the edges.
            var edge = Distance(u, v, 0.5, 0.43, 0.71, 0.81);
            Over(ref r, ref g, ref b, 0, 0, 0, 0x7A / 255.0 * Math.Clamp((edge - 0.24) / (0.78 - 0.24), 0, 1));

            // A little darker to the lower right, where the player bar's controls sit.
            var t = (u + v) / 2;
            if (t < 0.5) Over(ref r, ref g, ref b, Lerp(0, 6 / 255.0, t * 2), Lerp(0, 8 / 255.0, t * 2), Lerp(0, 10 / 255.0, t * 2), Lerp(0x2E, 0x7A, t * 2) / 255.0);
            else Over(ref r, ref g, ref b, Lerp(6 / 255.0, 0, t * 2 - 1), Lerp(8 / 255.0, 0, t * 2 - 1), Lerp(10 / 255.0, 0, t * 2 - 1), Lerp(0x7A, 0xB8, t * 2 - 1) / 255.0);

            var i = (y * Cells + x) * 4;
            pixels[i] = ToByte(b);
            pixels[i + 1] = ToByte(g);
            pixels[i + 2] = ToByte(r);
            pixels[i + 3] = 255;
        }
        var bitmap = new WriteableBitmap(Cells, Cells);
        using (var stream = bitmap.PixelBuffer.AsStream()) stream.Write(pixels, 0, pixels.Length);
        bitmap.Invalidate();
        return bitmap;
    }

    /// <summary>The cover cells sampled bilinearly, edges clamped, as XAML stretches a small picture.</summary>
    private static (double R, double G, double B) Sample(double[] cells, double u, double v)
    {
        double fx = Math.Clamp(u * CoverCells - 0.5, 0, CoverCells - 1), fy = Math.Clamp(v * CoverCells - 0.5, 0, CoverCells - 1);
        int x0 = (int)fx, y0 = (int)fy, x1 = Math.Min(x0 + 1, CoverCells - 1), y1 = Math.Min(y0 + 1, CoverCells - 1);
        double tx = fx - x0, ty = fy - y0;
        double At(int x, int y, int c) => cells[(y * CoverCells + x) * 3 + c];
        double Channel(int c) => Lerp(Lerp(At(x0, y0, c), At(x1, y0, c), tx), Lerp(At(x0, y1, c), At(x1, y1, c), tx), ty);
        return (Channel(0), Channel(1), Channel(2));
    }

    private static void Over(ref double r, ref double g, ref double b, double sr, double sg, double sb, double alpha)
    {
        if (!double.IsFinite(alpha) || alpha <= 0) return;
        alpha = Math.Min(alpha, 1);
        r += (sr - r) * alpha; g += (sg - g) * alpha; b += (sb - b) * alpha;
    }

    private static double Distance(double u, double v, double cx, double cy, double rx, double ry) =>
        Math.Sqrt(Math.Pow((u - cx) / rx, 2) + Math.Pow((v - cy) / ry, 2));

    private static double Lerp(double a, double b, double t) => a + (b - a) * t;

    private static byte ToByte(double value) => (byte)Math.Round(Math.Clamp(double.IsFinite(value) ? value : 0, 0, 1) * 255);
}
