#if DEVELOPMENT
using Segno.Core;
using DispatcherTimer = Segno.WinUI.Threading.DispatcherTimer;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using System.Runtime.InteropServices.WindowsRuntime;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Segno.WinUI.Services;

/// <summary>
/// Pictures of the window for checks on a computer without a screen (development builds, SEGNO_APP_PICTURES = a folder): a
/// file `name.want` in the folder becomes `name.png`, and an open menu or dialog
/// `name-menu.png`.
/// </summary>
public static class TestPictures
{
    public static void Watch(UIElement root)
    {
        if (AppPaths.TestSetting("SEGNO_APP_PICTURES") is not { Length: > 0 } folder) return;
        var timer = new DispatcherTimer(TimeSpan.FromMilliseconds(250), async (_, _) =>
        {
            if (Directory.EnumerateFiles(folder, "*.want").FirstOrDefault() is not { } want) return;
            File.Delete(want);
            foreach (var popup in VisualTreeHelper.GetOpenPopupsForXamlRoot(root.XamlRoot).Where(popup => popup.Child is not null))
                await DrawAsync((popup.Child as Microsoft.UI.Xaml.Controls.ContentControl)?.Content as UIElement ?? popup.Child, Path.ChangeExtension(want, null) + "-menu.png");
            await DrawAsync(root, Path.ChangeExtension(want, ".png"));
        });
        timer.IsEnabled = true;
    }

    private static async Task DrawAsync(UIElement root, string file)
    {
        var picture = new RenderTargetBitmap();
        await picture.RenderAsync(root);
        if (picture.PixelWidth == 0) return;
        var pixels = (await picture.GetPixelsAsync()).ToArray();
        using var stream = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
        encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, (uint)picture.PixelWidth, (uint)picture.PixelHeight,
            96, 96, pixels);
        await encoder.FlushAsync();
        stream.Seek(0);
        using var part = new MemoryStream();
        await stream.AsStreamForRead().CopyToAsync(part);
        await File.WriteAllBytesAsync(file, part.ToArray());
    }
}
#endif
