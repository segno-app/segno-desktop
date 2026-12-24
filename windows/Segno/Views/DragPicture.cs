using System.Runtime.InteropServices.WindowsRuntime;
using Segno.WinUI.Controls;
using Segno.WinUI.Services;
using Segno.WinUI.Themes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;

namespace Segno.WinUI.Views;

/// <summary>
/// What hangs at the pointer while something is dragged: a small cover with the title. By itself Windows takes a picture of the
/// whole element, and a large cover would hide the queue it goes to.
/// </summary>
public static class DragPicture
{
    /// <summary>Empty, inside the picture: it hangs beside the pointer, so the place to drop stays in sight. Windows takes no
    /// anchor outside the picture.</summary>
    private static readonly Thickness FromPointer = new(14, 16, 0, 0);

    public static async void Show(UIElement element, AppDrag drag, DragStartingEventArgs e)
    {
        var deferral = e.GetDeferral();
        if (await DrawAsync(element, drag) is { } picture) e.DragUI.SetContentFromSoftwareBitmap(picture, default);
        deferral.Complete();
    }

    /// <summary>Null when it cannot be drawn: Windows' own picture stays then.</summary>
    public static async Task<SoftwareBitmap?> DrawAsync(UIElement element, AppDrag drag)
    {
        // Only an element inside the window can be drawn: it is there unseen for that moment.
        if (element.XamlRoot?.Content is not Panel window) return null;
        var picture = new Border { Padding = FromPointer, Child = Make(drag) };
        var holder = new Canvas { Opacity = 0, IsHitTestVisible = false };
        holder.Children.Add(picture);
        window.Children.Add(holder);
        try
        {
            var target = new RenderTargetBitmap();
            await target.RenderAsync(picture);
            var pixels = await target.GetPixelsAsync();
            return SoftwareBitmap.CreateCopyFromBuffer(pixels, BitmapPixelFormat.Bgra8,
                target.PixelWidth, target.PixelHeight, BitmapAlphaMode.Premultiplied);
        }
        catch (Exception error)
        {
            UnhandledErrors.Caught(error, "drag picture");
            return null;
        }
        finally
        {
            window.Children.Remove(holder);
        }
    }

    private static Border Make(AppDrag drag)
    {
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        line.Children.Add(new CoverImage
        {
            CoverId = drag.CoverId,
            IsCircle = drag.IsArtist,
            PlaceholderGlyph = drag.IsArtist ? "\uE77B" : Glyph.MusicNote,
            Width = 28,
            Height = 28,
        });
        line.Children.Add(new TextBlock
        {
            Text = drag.Title,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            Foreground = Res.Brush("InkBrush"),
            MaxWidth = 240,
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        });
        var plate = new Border
        {
            Child = line,
            Padding = new Thickness(6, 6, 14, 6),
            CornerRadius = new CornerRadius(8),
            Background = Res.Brush("NoticeBaseBrush"),
            BorderBrush = Res.Brush("EdgeBrush"),
            BorderThickness = new Thickness(1),
        };
        AutomationProperties.SetAccessibilityView(plate, AccessibilityView.Raw);
        return plate;
    }
}
