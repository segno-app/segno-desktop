using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Segno.WinUI.Imaging;

/// <summary>
/// A decoded cover: BGRA8 premultiplied pixels, decoded off the UI thread at the size it is drawn. The XAML image
/// source is made on the UI thread on first use and shared by every view that shows this cover.
/// </summary>
public sealed class Bitmap
{
    private SoftwareBitmapSource? _source;
    private Task<ImageSource>? _sourceTask;

    private Bitmap(SoftwareBitmap pixels) => Pixels = pixels;

    public SoftwareBitmap Pixels { get; }

    public int PixelWidth => Pixels.PixelWidth;
    public int PixelHeight => Pixels.PixelHeight;

    /// <summary>Decodes image bytes (WebP, JPEG, PNG), scaled down when its shorter side is longer than <paramref name="side"/>
    /// pixels: it fills a square, so the shorter side is the one that must not be too small.</summary>
    public static async Task<Bitmap> DecodeAsync(byte[] bytes, int side = 0)
    {
        using var stream = new InMemoryRandomAccessStream();
        await stream.WriteAsync(bytes.AsBuffer());
        stream.Seek(0);
        var decoder = await BitmapDecoder.CreateAsync(stream);
        var transform = new BitmapTransform();
        var shorter = Math.Min(decoder.PixelWidth, decoder.PixelHeight);
        if (side > 0 && side < shorter)
        {
            transform.ScaledWidth = (uint)Math.Round(decoder.PixelWidth * (double)side / shorter);
            transform.ScaledHeight = (uint)Math.Round(decoder.PixelHeight * (double)side / shorter);
            transform.InterpolationMode = BitmapInterpolationMode.Fant;
        }
        var pixels = await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied,
            transform, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
        return new Bitmap(pixels);
    }

    /// <summary>The image source when it is already made, so a view can show the cover in the same frame.</summary>
    public ImageSource? ReadySource => _sourceTask is { IsCompletedSuccessfully: true } made ? made.Result : null;

    /// <summary>The image source for XAML; call on the UI thread.</summary>
    public Task<ImageSource> SourceAsync()
    {
        return _sourceTask ??= Make();

        async Task<ImageSource> Make()
        {
            _source = new SoftwareBitmapSource();
            await _source.SetBitmapAsync(Pixels);
            return _source;
        }
    }

    /// <summary>
    /// The picture averaged down to <paramref name="cells"/> × <paramref name="cells"/> colours (B, G, R as 0–1, row by
    /// row).
    /// </summary>
    private double[] Averaged(int cells)
    {
        var width = Pixels.PixelWidth;
        var height = Pixels.PixelHeight;
        var source = new byte[width * height * 4];
        Pixels.CopyToBuffer(source.AsBuffer());
        var cellsOut = new double[cells * cells * 3];
        for (var cy = 0; cy < cells; cy++)
        for (var cx = 0; cx < cells; cx++)
        {
            int x0 = cx * width / cells, x1 = Math.Max(x0 + 1, (cx + 1) * width / cells);
            int y0 = cy * height / cells, y1 = Math.Max(y0 + 1, (cy + 1) * height / cells);
            double b = 0, g = 0, r = 0;
            var n = 0;
            for (var y = y0; y < y1; y++)
            for (var x = x0; x < x1; x++)
            {
                var i = (y * width + x) * 4;
                b += source[i]; g += source[i + 1]; r += source[i + 2];
                n++;
            }
            var o = (cy * cells + cx) * 3;
            cellsOut[o] = b / n / 255; cellsOut[o + 1] = g / n / 255; cellsOut[o + 2] = r / n / 255;
        }
        return cellsOut;
    }

    /// <summary>The averaged cells desaturated to <paramref name="saturation"/>, as red, green, blue 0–1 per cell.</summary>
    public double[] BlurredColours(int cells, double saturation)
    {
        var averaged = Averaged(cells);
        var colours = new double[cells * cells * 3];
        for (var i = 0; i < cells * cells; i++)
        {
            double b = averaged[i * 3], g = averaged[i * 3 + 1], r = averaged[i * 3 + 2];
            var luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            colours[i * 3] = Math.Clamp(luma + (r - luma) * saturation, 0, 1);
            colours[i * 3 + 1] = Math.Clamp(luma + (g - luma) * saturation, 0, 1);
            colours[i * 3 + 2] = Math.Clamp(luma + (b - luma) * saturation, 0, 1);
        }
        return colours;
    }

    /// <summary>The picture as PNG bytes (the media flyout's thumbnail).</summary>
    public async Task<byte[]> ToPngAsync()
    {
        using var stream = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
        encoder.SetSoftwareBitmap(Pixels);
        await encoder.FlushAsync();
        var bytes = new byte[stream.Size];
        stream.Seek(0);
        await stream.ReadAsync(bytes.AsBuffer(), (uint)stream.Size, InputStreamOptions.None);
        return bytes;
    }
}
