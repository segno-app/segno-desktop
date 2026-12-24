using System.Runtime.CompilerServices;
using Segno.WinUI.Imaging;
using Segno.Core;
using Segno.Client;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Covers;

/// <summary>
/// Decoded covers: the core gives the file, which is decoded once off the UI thread at the size it is drawn and held in
/// a memory LRU. A cover in memory answers synchronously, so it is in the first frame.
/// </summary>
public sealed class CoverLoader(SegnoCore core)
{
    /// <summary>More than a page needs on most screens. A cover on screen stays in any case, held by its view; one that was
    /// dropped is read from the disk again. Windows holds a second copy of each, to draw it.</summary>
    private const long MemoryBudgetBytes = 64L * 1024 * 1024;

    /// <summary>A cover that is missing or failed is asked for again after this (when a view asks for it).</summary>
    private static readonly TimeSpan RetryWait = TimeSpan.FromSeconds(15);

    private readonly object _gate = new();
    private readonly Dictionary<string, LinkedListNode<Entry>> _memory = new();
    /// <summary>By cover, the sizes in memory.</summary>
    private readonly Dictionary<string, List<int>> _sizes = new();
    private readonly LinkedList<Entry> _order = new();
    private readonly Dictionary<string, Task<Bitmap?>> _inflight = new();
    /// <summary>Covers Segno had not or that failed: not asked again before this (Environment.TickCount64).</summary>
    private readonly Dictionary<string, long> _retryAfter = new();
    /// <summary>Native pixel memory the GC is told about, given back when the bitmap is collected.</summary>
    private static readonly ConditionalWeakTable<Bitmap, PixelPressure> Pressure = new();
    private readonly SemaphoreSlim _decodes = new(3);
    private long _bytes;

    /// <summary>The sides covers are decoded at.</summary>
    private static readonly int[] Steps = [64, 96, 128, 160, 208, 256, 320, 400, 472, 640, 800, 960, 1200, 1440];

    /// <summary>The side to decode a cover at for a place where it is drawn with at most <paramref name="pixels"/>. The place
    /// has this one size in every window, so a resize only stretches the picture. Not simply the file's own size: drawn
    /// much smaller it would shimmer, because the screen's scaling skips pixels.</summary>
    public static int StepFor(int pixels) => pixels is > SharedFile and <= SharedFileServes
        ? SharedFile
        : Steps.FirstOrDefault(step => step >= pixels, Steps[^1]);

    /// <summary>A copy decoded at <paramref name="side"/> looks sharp with <paramref name="pixels"/>: it is large enough,
    /// and not so large that it would shimmer.</summary>
    public static bool Fits(int side, int pixels) =>
        (side >= pixels || (side == SharedFile && pixels <= SharedFileServes)) && side <= pixels * 2.5;

    /// <summary>The screen's scaling, as the covers on it found it.</summary>
    public double Scale { get; set; } = 1;

    /// <summary>Gets a cover ready for a place at most <paramref name="width"/> wide, before the page it is on opens. Goes on after
    /// <paramref name="most"/> at the latest; the cover is still loaded then.</summary>
    public async Task PrepareAsync(string coverId, double width, TimeSpan most)
    {
        var pixels = (int)Math.Round(width * Scale);
        if (Fits(AnyReady(coverId, pixels).Side, pixels)) return;
        await Task.WhenAny(Ready(), Task.Delay(most));

        async Task Ready()
        {
            if (await LoadAsync(coverId, StepFor(pixels)) is { } bitmap) await bitmap.SourceAsync();
        }
    }

    /// <summary>The decoded cover when it is in memory, else null.</summary>
    /// <param name="pixels">The side of the square it fills on the screen.</param>
    public Bitmap? TryGet(string coverId, int pixels)
    {
        lock (_gate)
        {
            if (!_memory.TryGetValue(Key(coverId, pixels), out var node)) return null;
            _order.Remove(node);
            _order.AddFirst(node);
            return node.Value.Bitmap;
        }
    }

    /// <summary>The cover in any size, ready to be drawn: the smallest that is large enough, else the largest. It stands
    /// in until the right one is there, so that a cover never goes through an empty tile.</summary>
    public (ImageSource? Source, int Side) AnyReady(string coverId, int pixels)
    {
        lock (_gate)
        {
            if (!_sizes.TryGetValue(coverId, out var sizes)) return (null, 0);
            ImageSource? best = null;
            var has = 0;
            foreach (var size in sizes)
            {
                var better = best is null || (has < pixels ? size > has : size >= pixels && size < has);
                if (better && _memory[Key(coverId, size)].Value.Bitmap.ReadySource is { } source) (best, has) = (source, size);
            }
            return (best, has);
        }
    }

    private void Drop(LinkedListNode<Entry> node)
    {
        var (coverId, pixels, _, size) = node.Value;
        _order.Remove(node);
        _memory.Remove(Key(coverId, pixels));
        _bytes -= size;
        var sizes = _sizes[coverId];
        sizes.Remove(pixels);
        if (sizes.Count == 0) _sizes.Remove(coverId);
    }

    /// <summary>Loads and decodes a cover; null when Segno has none or it cannot be read.</summary>
    public Task<Bitmap?> LoadAsync(string coverId, int pixels)
    {
        var key = Key(coverId, pixels);
        lock (_gate)
        {
            if (_memory.TryGetValue(key, out var node)) return Task.FromResult<Bitmap?>(node.Value.Bitmap);
            if (_inflight.TryGetValue(key, out var running)) return running;
            if (_retryAfter.TryGetValue(key, out var after))
            {
                if (Environment.TickCount64 < after) return Task.FromResult<Bitmap?>(null);
                _retryAfter.Remove(key);
            }
            var task = Task.Run(() => ReadAsync(coverId, pixels, key));
            _inflight[key] = task;
            return task;
        }
    }

    private async Task<Bitmap?> ReadAsync(string coverId, int pixels, string key)
    {
        try
        {
            Bitmap bitmap;
            try
            {
                bitmap = await DecodeAsync(await FileAsync(coverId, pixels, again: false).ConfigureAwait(false), pixels).ConfigureAwait(false);
            }
            catch (Exception error) when (error is not ReadException)
            {
                // A damaged file: the core reads it from Segno again.
                bitmap = await DecodeAsync(await FileAsync(coverId, pixels, again: true).ConfigureAwait(false), pixels).ConfigureAwait(false);
            }
            Remember(coverId, pixels, bitmap);
            return bitmap;
        }
        catch (Exception error)
        {
            if (error is not ReadException) Log.Failed($"cover {coverId}", error);
            lock (_gate) _retryAfter[key] = Environment.TickCount64 + (long)RetryWait.TotalMilliseconds;
            return null;
        }
        finally
        {
            lock (_gate) _inflight.Remove(key);
        }
    }

    private Task<string> FileAsync(string coverId, int pixels, bool again) =>
        core.Cover(new Cover(coverId, false), (uint)(pixels is > 96 and < SharedFile ? SharedFile : pixels), again);

    /// <summary>One file for the covers of every shelf, grid and page up to this size; only small rows have their own.</summary>
    private const int SharedFile = 472;

    /// <summary>The largest cover that file serves: the detail pages' largest at 125 %, where nobody sees the stretch.</summary>
    private const int SharedFileServes = 500;

    private async Task<Bitmap> DecodeAsync(string path, int pixels)
    {
        await _decodes.WaitAsync().ConfigureAwait(false);
        try
        {
            var bytes = await File.ReadAllBytesAsync(path).ConfigureAwait(false);
            return await Bitmap.DecodeAsync(bytes, pixels).ConfigureAwait(false);
        }
        finally
        {
            _decodes.Release();
        }
    }

    /// <summary>
    /// Keeps a decoded cover in the memory LRU. An evicted bitmap is not disposed (a view may still draw it); it goes
    /// with the last view that holds it, and the GC knows its pixel memory, so that happens soon.
    /// </summary>
    private void Remember(string coverId, int pixels, Bitmap bitmap)
    {
        var size = (long)bitmap.PixelWidth * bitmap.PixelHeight * 4;
        Pressure.AddOrUpdate(bitmap, new PixelPressure(size));
        lock (_gate)
        {
            var key = Key(coverId, pixels);
            if (_memory.ContainsKey(key)) return;
            var node = _order.AddFirst(new Entry(coverId, pixels, bitmap, size));
            _memory[key] = node;
            _bytes += size;
            if (_sizes.TryGetValue(coverId, out var sizes)) sizes.Add(pixels);
            else _sizes[coverId] = [pixels];
            while (_bytes > MemoryBudgetBytes && _order.Last is { } last && last != node) Drop(last);
        }
    }

    private static string Key(string coverId, int pixels) => $"{coverId}|{pixels}";

    private sealed record Entry(string CoverId, int Pixels, Bitmap Bitmap, long Size);

    /// <summary>Tells the GC about a bitmap's native pixels while the bitmap lives (collected with it).</summary>
    private sealed class PixelPressure
    {
        private readonly long _bytes;

        public PixelPressure(long bytes)
        {
            _bytes = bytes;
            GC.AddMemoryPressure(bytes);
        }

        ~PixelPressure() => GC.RemoveMemoryPressure(_bytes);
    }
}
