using Segno.WinUI.Views;
using Segno.WinUI.Covers;
using Segno.WinUI.Imaging;
using Segno.WinUI.Services;
using Segno.WinUI.Themes;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;

namespace Segno.WinUI.Controls;

/// <summary>
/// A cover from Segno in a rounded square (or a circle for artists). Its picture is decoded for the largest size it has in
/// its place (<see cref="Largest"/>), so a resize stretches it and replaces nothing. Until that copy is there it
/// shows the cover in any other size, from memory in the same frame or a small one that is quicker to get. Only a cover of
/// which there is nothing at all has a quiet tile, after a moment; one that does not exist has a note on it. Recycled rows
/// never show the previous cover.
/// With <see cref="Crossfades"/> (Now Playing) the old cover stays until the new one can fade in.
/// </summary>
public sealed partial class CoverImage : Grid
{
    public static readonly DependencyProperty CoverIdProperty = DependencyProperty.Register(nameof(CoverId), typeof(string),
        typeof(CoverImage), new PropertyMetadata(null, (d, _) => ((CoverImage)d).Request()));

    public static readonly DependencyProperty IsCircleProperty = DependencyProperty.Register(nameof(IsCircle), typeof(bool),
        typeof(CoverImage), new PropertyMetadata(false, (d, _) => ((CoverImage)d).UpdateShape()));

    public static readonly DependencyProperty RadiusProperty = DependencyProperty.Register(nameof(Radius), typeof(double),
        typeof(CoverImage), new PropertyMetadata(double.NaN, (d, _) => ((CoverImage)d).UpdateShape()));

    public static readonly DependencyProperty PlaceholderGlyphProperty = DependencyProperty.Register(nameof(PlaceholderGlyph),
        typeof(string), typeof(CoverImage), new PropertyMetadata(Glyph.MusicNote, (d, e) => ((CoverImage)d)._note.Glyph = (string)e.NewValue));

    private static readonly Brush Tile = Res.Brush("CoverTileBrush");

    private static readonly Brush Nothing = new SolidColorBrush(Colors.Transparent);

    /// <summary>For a cover that comes into an empty tile, and for the tile.</summary>
    private static readonly TimeSpan AppearTime = TimeSpan.FromMilliseconds(160);

    /// <summary>A cover from this computer is there sooner.</summary>
    private static readonly TimeSpan Patience = TimeSpan.FromMilliseconds(120);

    /// <summary>In pixels: what a shelf's cover has, so mostly in memory or on this computer already.</summary>
    public const int Small = 256;

    private static readonly TimeSpan FadeTime = TimeSpan.FromMilliseconds(250);

    // Two picture layers: _picture is the one shown, _other the one a cross-fade brings in.
    private Border _picture = new();
    private ImageBrush _brush = new() { Stretch = Stretch.UniformToFill };
    private Border _other = new();
    private ImageBrush _otherBrush = new() { Stretch = Stretch.UniformToFill };
    private readonly Border _edge = new()
    {
        BorderBrush = Res.Brush("EdgeBrush"), BorderThickness = new Thickness(0.5), IsHitTestVisible = false, Visibility = Visibility.Collapsed,
    };
    private readonly FontIcon _note = new() { Glyph = Glyph.MusicNote, Foreground = Res.Brush("InkFaintBrush") };
    private string? _requested;
    private int _requestedPixels;
    private string? _shownId;
    private int _generation;
    private Storyboard? _fade;

    public CoverImage()
    {
        Background = Nothing;
        Children.Add(_note);
        _emptyTimer.Tick += (_, _) => { if (string.IsNullOrEmpty(CoverId)) ShowEmpty(); };
        _other.Opacity = 0;
        _other.Background = _otherBrush;
        Children.Add(_other);
        Children.Add(_picture);
        _picture.Opacity = 0;
        _picture.Background = _brush;
        Canvas.SetZIndex(_edge, 1);
        Children.Add(_edge);
        SizeChanged += (_, _) =>
        {
            UpdateShape();
            // Its picture is on screen and only stretched, or on its way. Another is due only at another display scaling.
            if (_requested is not null && _requested == CoverId) RequestOnceSized(this);
            else Request();
        };
        Loaded += (_, _) => Request();
        UpdateShape();
    }

    public string? CoverId { get => (string?)GetValue(CoverIdProperty); set => SetValue(CoverIdProperty, value); }
    public bool IsCircle { get => (bool)GetValue(IsCircleProperty); set => SetValue(IsCircleProperty, value); }

    /// <summary>Only for a cover that fills its window: its corners, and it has no edge.</summary>
    public double Radius { get => (double)GetValue(RadiusProperty); set => SetValue(RadiusProperty, value); }
    public string PlaceholderGlyph { get => (string)GetValue(PlaceholderGlyphProperty); set => SetValue(PlaceholderGlyphProperty, value); }

    /// <summary>How wide it gets in its place when that changes with the window; 0: it has one size.</summary>
    public double Largest { get; set; }

    /// <summary>A new cover cross-fades from the one shown instead of passing through the placeholder (Now Playing).</summary>
    public bool Crossfades { get; set; }

    /// <summary>The corners of a cover this wide.</summary>
    public static double CornerFor(double size) => size < 48 ? 4 : size < 120 ? 6 : 8;

    /// <summary>A collage is transparent in places and stands as it is: without corners, edge and ground, also while it is on
    /// its way.</summary>
    private bool IsBare => Segno.Core.Records.IsCollage(_shownId ?? _requested);

    private void UpdateShape()
    {
        var size = Math.Max(ActualWidth, Width is > 0 ? Width : 0);
        var radius = IsBare ? 0 : IsCircle ? size / 2 : double.IsNaN(Radius) ? CornerFor(size) : Radius;
        if (radius != _radius)
        {
            _radius = radius;
            CornerRadius = _picture.CornerRadius = _other.CornerRadius = _edge.CornerRadius = new CornerRadius(radius);
        }
        _edge.Visibility = Background == Tile && double.IsNaN(Radius) ? Visibility.Visible : Visibility.Collapsed;
        if (_note.Visibility == Visibility.Visible) _note.FontSize = Math.Clamp((ActualWidth > 0 ? ActualWidth : 40) * 0.36, 11, 48);
    }

    private double _radius = double.NaN;

    private static readonly HashSet<CoverImage> Resized = [];
    private static DispatcherTimer? _rested;

    /// <summary>Waits until the size rests: dragging the window's edge takes every cover on screen through several sizes, and each would be decoded.</summary>
    private static void RequestOnceSized(CoverImage cover)
    {
        if (_rested is null)
        {
            _rested = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(250) };
            _rested.Tick += (_, _) =>
            {
                _rested.Stop();
                var covers = Resized.ToList();
                Resized.Clear();
                foreach (var resized in covers.Where(resized => resized.IsLoaded)) resized.Request();
            };
        }
        Resized.Add(cover);
        _rested.Stop();
        _rested.Start();
    }

    private readonly DispatcherTimer _emptyTimer = new() { Interval = TimeSpan.FromMilliseconds(500) };

    private void ShowEmpty()
    {
        _emptyTimer.Stop();
        StopFade();
        _requested = null;
        _shownId = null;
        _picture.Opacity = 0;
        _other.Opacity = 0;
        Background = Tile;
        _note.Visibility = Visibility.Visible;
        UpdateShape();
    }

    /// <summary>The loader, the pixels this control has on the screen at most and the side to decode its cover at, or null
    /// before layout.</summary>
    private (CoverLoader Loader, int Most, int Pixels)? Drawn()
    {
        if (AppServices.Current?.Covers is not { } loader || ActualWidth < 1 || XamlRoot is null) return null;
        loader.Scale = XamlRoot.RasterizationScale;
        var most = (int)Math.Round((Largest > 0 ? Largest : ActualWidth) * loader.Scale);
        return (loader, most, CoverLoader.StepFor(most));
    }

    /// <summary>Loads <paramref name="id"/> at this control's size into the cover cache, to be ready when it is shown
    /// (Now Playing prefetches the next album's cover).</summary>
    public async void Prefetch(string id)
    {
        if (Drawn() is not var (loader, _, pixels) || loader.TryGet(id, pixels) is not null) return;
        try
        {
            if (await loader.LoadAsync(id, pixels) is { } bitmap) await bitmap.SourceAsync();
        }
        catch (Exception error)
        {
            UnhandledErrors.Caught(error, "cover prefetch");
        }
    }

    private void Request()
    {
        var id = string.IsNullOrEmpty(CoverId) ? null : CoverId;
        if (id is null)
        {
            // A cover that goes empty for a moment (the player between two songs, a Connect snapshot replacing the
            // queue) keeps its picture: only an emptiness that lasts shows the note, so Now Playing does not flicker.
            if (_requested is null) ShowEmpty();
            else _emptyTimer.Start();
            return;
        }
        _emptyTimer.Stop();
        if (Drawn() is not var (loader, most, pixels) || (_requested == id && _requestedPixels == pixels)) return;
        var (source, side) = loader.AnyReady(id, most);
        var sharp = CoverLoader.Fits(side, most);
        // It was used: so it stays in memory.
        if (sharp) _ = loader.TryGet(id, side);
        (_requested, _requestedPixels) = (id, pixels);
        var generation = ++_generation;
        if (_shownId != id)
        {
            if (Crossfades && _shownId is not null)
            {
                if (source is not null) FadeTo(source, id, FadeTime);
            }
            else if (source is not null) Show(source, id);
            else Clear();
        }
        else if (sharp) Sharpen(source!, id);
        if (!sharp) _ = Load(loader, id, pixels, generation);
    }

    /// <summary>Another cover now, of which there is nothing yet: never the previous one's picture.</summary>
    private void Clear()
    {
        StopFade();
        _picture.OpacityTransition = null;
        _picture.Opacity = 0;
        _other.Opacity = 0;
        _note.Visibility = Visibility.Collapsed;
        BackgroundTransition = null;
        Background = Nothing;
        _shownId = null;
        UpdateShape();
    }

    /// <summary>Covers whose picture is on its way.</summary>
    public static int Waiting { get; private set; }

    private async Task Load(CoverLoader loader, string id, int pixels, int generation)
    {
        Waiting++;
        try
        {
            var loading = loader.LoadAsync(id, pixels);
            if (_shownId != id) await ShowMeanwhile(loader, id, pixels, generation, loading);
            var bitmap = await loading;
            if (generation != _generation || id != CoverId) return;
            if (bitmap is null)
            {
                Failed(id);
                return;
            }
            var source = await bitmap.SourceAsync();
            // Asked again after the wait: a newer cover may be shown by now.
            if (generation != _generation) return;
            if (_shownId == id)
            {
                Sharpen(source, id);
                return;
            }
            if (_shownId is null) Show(source, id, soft: true);
            else FadeTo(source, id, FadeTime);
        }
        catch (Exception error)
        {
            UnhandledErrors.Caught(error, "cover");
            if (generation == _generation) Failed(id);
        }
        finally
        {
            Waiting--;
        }
    }

    /// <summary>The cover shown, now in the right size. It comes over the old one, which stays underneath, and at once: a
    /// fade would draw the eye to it.</summary>
    private void Sharpen(ImageSource source, string id) => FadeTo(source, id, TimeSpan.Zero);

    /// <summary>While the right size takes its time: a small copy, which is there sooner, and the quiet tile until then.</summary>
    private async Task ShowMeanwhile(CoverLoader loader, string id, int pixels, int generation, Task<Bitmap?> loading)
    {
        await Task.WhenAny(loading, Task.Delay(Patience));
        if (loading.IsCompleted || generation != _generation) return;
        if (_shownId is null)
        {
            BackgroundTransition = new BrushTransition { Duration = AppearTime };
            Background = IsBare ? Nothing : Tile;
            UpdateShape();
        }
        if (pixels <= Small) return;
        var small = loader.LoadAsync(id, Small);
        await Task.WhenAny(loading, small);
        if (loading.IsCompleted || await small is not { } bitmap) return;
        var source = await bitmap.SourceAsync();
        if (generation != _generation || id != CoverId || _shownId == id) return;
        if (_shownId is null) Show(source, id, soft: true);
        else FadeTo(source, id, FadeTime);
    }

    /// <summary>No picture of <paramref name="id"/> to show: the empty tile, not the cover before it. The next request
    /// tries again.</summary>
    private void Failed(string id)
    {
        if (_shownId != id) ShowEmpty();
        else _requested = null;
    }

    /// <param name="soft">A cover that was waited for comes in softly instead of popping up.</param>
    private void Show(ImageSource source, string id, bool soft = false)
    {
        _brush.ImageSource = source;
        _picture.OpacityTransition = soft && AlbumTint.Animates && !StartCurtain.IsDown ? new ScalarTransition { Duration = AppearTime } : null;
        _picture.Opacity = 1;
        _other.Opacity = 0;
        Showing(id);
    }

    /// <summary>The tile stays behind the picture. It comes in slowly, because Windows can draw a picture a frame or two after it
    /// was set, and the tile would flash until then.</summary>
    private void Showing(string id)
    {
        _shownId = id;
        if (Background == Nothing) BackgroundTransition = new BrushTransition { Duration = AppearTime };
        Background = IsBare ? Nothing : Tile;
        _note.Visibility = Visibility.Collapsed;
        UpdateShape();
    }

    /// <summary>Brings <paramref name="source"/> in over what is shown (at once with animations off).</summary>
    private void FadeTo(ImageSource source, string id, TimeSpan time)
    {
        StopFade();
        _picture.OpacityTransition = _other.OpacityTransition = null;
        (_picture, _other) = (_other, _picture);
        (_brush, _otherBrush) = (_otherBrush, _brush);
        _brush.ImageSource = source;
        // The incoming layer on top.
        Children.Remove(_picture);
        Children.Add(_picture);
        var same = _shownId == id;
        Showing(id);
        var outgoing = _other;
        if (!AlbumTint.Animates || StartCurtain.IsDown || outgoing.Opacity == 0)
        {
            _picture.Opacity = 1;
            outgoing.Opacity = 0;
            return;
        }
        if (time == TimeSpan.Zero)
        {
            // The old one stays underneath: a picture new to the screen can take several frames to be drawn.
            _picture.Opacity = 1;
            return;
        }
        _picture.Opacity = 0;
        var animation = new DoubleAnimation { From = 0, To = 1, Duration = time, EasingFunction = new CubicEase { EasingMode = EasingMode.EaseInOut } };
        Storyboard.SetTarget(animation, _picture);
        Storyboard.SetTargetProperty(animation, "Opacity");
        var story = new Storyboard { Children = { animation } };
        story.Completed += (_, _) =>
        {
            if (_fade != story) return;
            _fade = null;
            _picture.Opacity = 1;
            if (!same) outgoing.Opacity = 0;
        };
        _fade = story;
        story.Begin();
    }

    /// <summary>Ends a running cross-fade at its end: the incoming cover shown, the outgoing one hidden.</summary>
    private void StopFade()
    {
        if (_fade is not { } running) return;
        _fade = null;
        running.Stop();
        _picture.Opacity = 1;
        _other.Opacity = 0;
    }
}
