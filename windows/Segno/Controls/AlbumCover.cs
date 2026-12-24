using Segno.WinUI.Views;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Shapes;

namespace Segno.WinUI.Controls;

/// <summary>
/// An album's or playlist's cover with its marks, as section 4 of the design guide has them: the rating top right, and
/// bottom left one of ▶ (when the pointer rests), the playing mark or the ring of an unfinished album. A cover under 64 stands in a row and has no marks: under the pointer it darkens, and a click
/// on it plays.
/// </summary>
public sealed partial class AlbumCover : Grid
{
    public static readonly DependencyProperty ItemProperty = DependencyProperty.Register(nameof(Item), typeof(AlbumItem),
        typeof(AlbumCover), new PropertyMetadata(null, (d, _) => ((AlbumCover)d).Update()));

    public static readonly DependencyProperty SizeProperty = DependencyProperty.Register(nameof(Size), typeof(double),
        typeof(AlbumCover), new PropertyMetadata(64.0, (d, _) => ((AlbumCover)d).Update()));

    public static readonly DependencyProperty CoverIdProperty = DependencyProperty.Register(nameof(CoverId), typeof(string),
        typeof(AlbumCover), new PropertyMetadata(null, (d, _) => ((AlbumCover)d).Update()));

    public static readonly DependencyProperty PlayCommandProperty = DependencyProperty.Register(nameof(PlayCommand),
        typeof(System.Windows.Input.ICommand), typeof(AlbumCover), new PropertyMetadata(null));

    public static readonly DependencyProperty PlaceholderGlyphProperty = DependencyProperty.Register(nameof(PlaceholderGlyph),
        typeof(string), typeof(AlbumCover), new PropertyMetadata(null, (d, _) => ((AlbumCover)d).Update()));

    public static readonly DependencyProperty HoverOnSelfProperty = DependencyProperty.Register(nameof(HoverOnSelf), typeof(bool),
        typeof(AlbumCover), new PropertyMetadata(false));

    public static readonly DependencyProperty PlaylistProperty = DependencyProperty.Register(nameof(Playlist), typeof(PlaylistItem),
        typeof(AlbumCover), new PropertyMetadata(null, (d, _) => ((AlbumCover)d).Update()));

    // Most covers carry no mark, and a page has dozens of covers: each mark is made when a cover first shows it.
    private Border? _badge;
    private Border? _chip;
    private Border? _ring;
    private Button? _play;
    private Storyboard? _fade;
    private readonly DispatcherTimer _rest = new() { Interval = TimeSpan.FromMilliseconds(150) };
    private bool _isOver;
    private bool _showsPlay;

    public AlbumCover()
    {
        Image = new CoverImage();
        Children.Add(Image);
        _rest.Tick += (_, _) => { _rest.Stop(); ShowPlay(); };
        // A cover with no card or row around it (a playlist tile) follows the pointer itself.
        PointerEntered += (_, _) => { if (HoverOnSelf) PointerIn(); };
        PointerExited += (_, _) => { if (HoverOnSelf) PointerOut(); };
        // The playing chip and the badge follow by themselves: playback, and a rating from a menu or another device.
        Views.Following.Playback(this, Update);
        Loaded += (_, _) =>
        {
            if (Services.AppServices.Current?.Music is not { } music) return;
            music.RatingChanged -= OnRatingChanged;
            music.RatingChanged += OnRatingChanged;
        };
        Unloaded += (_, _) =>
        {
            if (Services.AppServices.Current?.Music is { } music) music.RatingChanged -= OnRatingChanged;
            // The page went away under the pointer: nothing says then that it left.
            if (_isOver) PointerOut();
        };
        Update();
    }

    /// <summary>The picture itself (the cover flight starts from it).</summary>
    public CoverImage Image { get; }

    public AlbumItem? Item { get => (AlbumItem?)GetValue(ItemProperty); set => SetValue(ItemProperty, value); }
    public double Size { get => (double)GetValue(SizeProperty); set => SetValue(SizeProperty, value); }

    /// <summary>The number of stars: not where every album has four or five.</summary>
    public bool ShowRating { get; set; } = true;

    /// <summary>The playlist whose picture it is.</summary>
    public PlaylistItem? Playlist { get => (PlaylistItem?)GetValue(PlaylistProperty); set => SetValue(PlaylistProperty, value); }

    /// <summary>Without an album: the picture to show (a playlist's).</summary>
    public string? CoverId { get => (string?)GetValue(CoverIdProperty); set => SetValue(CoverIdProperty, value); }

    /// <summary>Without an album: what ▶ does.</summary>
    public System.Windows.Input.ICommand? PlayCommand { get => (System.Windows.Input.ICommand?)GetValue(PlayCommandProperty); set => SetValue(PlayCommandProperty, value); }

    public string? PlaceholderGlyph { get => (string?)GetValue(PlaceholderGlyphProperty); set => SetValue(PlaceholderGlyphProperty, value); }

    /// <summary>The cover watches the pointer itself instead of its host telling it.</summary>
    public bool HoverOnSelf { get => (bool)GetValue(HoverOnSelfProperty); set => SetValue(HoverOnSelfProperty, value); }

    /// <summary>What ▶ is called, for a screen reader.</summary>
    public string PlayName { get; set; } = "Play playlist";

    private bool IsInRow => Size < 64;

    private bool CanPlay => Item is not null || PlayCommand is not null;

    private void OnRatingChanged(string? albumId)
    {
        if (albumId is null || Item?.Id == albumId) Update();
    }

    /// <summary>The set of marks for a cover of this size.</summary>
    private static (double Disc, double Inset, double Number, double Corner, double Ring, double Play, double Sign) MarksFor(double size) =>
        size < 120 ? (16, 5, 10, 4.5, 12, 28, 11) : (20, 7, 12, 5.6, 14, 36, 14);

    /// <summary>The pointer came in: ▶ shows once it rests 150 ms, so sweeping past lights nothing.</summary>
    public void PointerIn()
    {
        if (!CanPlay) return;
        _isOver = true;
        Update();
        _rest.Start();
    }

    /// <summary>The pointer left, or a drag began: ▶ goes at once.</summary>
    public void PointerOut()
    {
        _rest.Stop();
        _isOver = _showsPlay = false;
        _fade?.Stop();
        if (_play is not null) _play.Opacity = 0;
        Update();
    }

    /// <summary>Called again by the host when the item's state (playing, rating) changed under the same item.</summary>
    public void Refresh() => Update();

    private void Update()
    {
        var size = Size;
        Width = Height = size;
        Image.Width = Image.Height = size;
        Image.CoverId = Item?.CoverId ?? CoverId;
        if (PlaceholderGlyph is { } placeholder) Image.PlaceholderGlyph = placeholder;
        var marks = MarksFor(size);
        var inset = new Thickness(marks.Inset);
        var round = new CornerRadius(marks.Disc / 2);
        var item = Item;

        if (Shows(_badge, !IsInRow && ShowRating && item?.HasRating == true))
        {
            var mark = _badge ??= Add(NewMark(HorizontalAlignment.Right, VerticalAlignment.Top, new TextBlock
            {
                Foreground = Res.Brush("GlassInkBrush"), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
            }));
            mark.MinWidth = mark.Height = marks.Disc;
            mark.CornerRadius = new CornerRadius(marks.Corner);
            mark.Margin = inset;
            var text = (TextBlock)mark.Child;
            text.FontSize = marks.Number;
            text.Text = item!.RatingText;
        }

        var playing = item?.Mark ?? Playlist?.Mark;
        if (Shows(_chip, !IsInRow && !_showsPlay && playing is not null))
        {
            var mark = _chip ??= Add(NewMark(HorizontalAlignment.Left, VerticalAlignment.Bottom,
                new FontIcon { Foreground = Res.Brush("GlassInkBrush"), RenderTransform = new TranslateTransform() }));
            mark.Width = mark.Height = marks.Disc;
            mark.CornerRadius = round;
            mark.Margin = inset;
            var sign = (FontIcon)mark.Child;
            sign.Glyph = playing!.Glyph;
            sign.FontSize = Glyph.SizeIn(marks.Disc, playing.Glyph);
            // The quiet speaker stands at the left of its box, where the waves would follow.
            ((TranslateTransform)sign.RenderTransform).X = playing.Glyph == Glyph.Volume0 ? Math.Round(sign.FontSize * 0.3125) : 0;
        }

        if (Shows(_ring, !IsInRow && !_showsPlay && playing is null && item?.ShowsRing == true))
        {
            var mark = _ring ??= Add(NewMark(HorizontalAlignment.Left, VerticalAlignment.Bottom, new Heard()));
            mark.Width = mark.Height = marks.Disc;
            mark.CornerRadius = round;
            mark.Margin = inset;
            ((Heard)mark.Child).Show(marks.Ring, 2.5, item!.HeardPart);
        }

        if (Shows(_play, IsInRow ? _isOver : _showsPlay))
        {
            var mark = _play ??= Add(NewPlay());
            var side = IsInRow ? size : marks.Play;
            mark.Width = mark.Height = side;
            mark.CornerRadius = IsInRow ? new CornerRadius(CoverImage.CornerFor(size)) : new CornerRadius(side / 2);
            mark.Margin = IsInRow ? new Thickness(0) : inset;
            // The triangle fills 0.876 of its box, and the box already moves it a little to the right.
            mark.FontSize = (IsInRow ? Math.Max(11, size * 0.28) : marks.Sign) / 0.876;
            var resumes = item?.IsUnfinished == true;
            var ring = ((Grid)mark.Content).Children.OfType<Heard>().Single();
            var large = IsInRow ? size >= 48 : size >= 120;
            if (Shows(ring, resumes)) ring.Show(large ? 30 : 24, large ? 2.5 : 2, Math.Clamp(item!.HeardPart, 0.05, 0.95));
            var words = item?.PlayWords ?? Playlist?.PlayWords ?? "Play";
            if (!Equals(ToolTipService.GetToolTip(mark), words)) ToolTipService.SetToolTip(mark, words);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(mark, item is null && Playlist is null ? PlayName : words);
        }
    }

    /// <summary>Shows or hides a mark that was made already; the answer is whether it shows.</summary>
    private static bool Shows(FrameworkElement? mark, bool shown)
    {
        if (mark is not null) mark.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        return shown;
    }

    private T Add<T>(T mark) where T : FrameworkElement
    {
        Children.Add(mark);
        return mark;
    }

    private static Border NewMark(HorizontalAlignment across, VerticalAlignment down, UIElement sign) => new()
    {
        HorizontalAlignment = across, VerticalAlignment = down, Child = sign, BackgroundSizing = BackgroundSizing.OuterBorderEdge,
        Background = Res.Brush("GlassBrush"), BorderBrush = Res.Brush("EdgeBrush"), BorderThickness = new Thickness(0.5),
    };

    /// <summary>▶ on glass, or in a row the darkened cover itself.</summary>
    private Button NewPlay()
    {
        var ground = Res.Brush(IsInRow ? "GlassShadeBrush" : "GlassPlayBrush");
        var ink = Res.Brush("GlassInkBrush");
        var edge = Res.Brush("EdgeBrush");
        var play = new Button
        {
            Padding = new Thickness(0), BorderThickness = new Thickness(IsInRow ? 0 : 0.5), BorderBrush = edge, Background = ground, Foreground = ink,
            BackgroundSizing = BackgroundSizing.OuterBorderEdge, Opacity = 0, IsTabStop = false,
            HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Bottom,
            FontFamily = (FontFamily)Application.Current.Resources["SymbolThemeFontFamily"],
            Content = new Grid
            {
                Children =
                {
                    new Heard("GlassPlayTrackBrush"),
                    new TextBlock { Text = Glyph.Play, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center },
                },
            },
        };
        foreach (var state in new[] { "PointerOver", "Pressed" })
        {
            play.Resources[$"ButtonBackground{state}"] = IsInRow ? ground : Res.Brush("GlassPlayHoverBrush");
            play.Resources[$"ButtonForeground{state}"] = ink;
            play.Resources[$"ButtonBorderBrush{state}"] = edge;
        }
        play.Click += (_, _) => (Item?.Play ?? PlayCommand)?.Execute(null);
        // A click on ▶ is not a click on the card or row around it (which opens the album).
        play.Tapped += (_, e) => e.Handled = true;
        play.DoubleTapped += (_, e) => e.Handled = true;
        return play;
    }

    private void ShowPlay()
    {
        if (!CanPlay || !_isOver) return;
        _showsPlay = true;
        Update();
        if (_play is null) return;
        if (_fade is null)
        {
            var fade = new DoubleAnimation { To = 1, Duration = TimeSpan.FromMilliseconds(120) };
            Storyboard.SetTarget(fade, _play);
            Storyboard.SetTargetProperty(fade, "Opacity");
            _fade = new Storyboard { Children = { fade } };
        }
        _fade.Begin();
    }

    /// <summary>The ring of an unfinished album: from the top and clockwise as far as it was heard.</summary>
    private sealed partial class Heard : Grid
    {
        private readonly Ellipse _whole = new();
        private readonly Microsoft.UI.Xaml.Shapes.Path _part = new() { Stroke = Res.Brush("GlassInkBrush") };

        public Heard(string track = "GlassRingTrackBrush")
        {
            _whole.Stroke = Res.Brush(track);
            HorizontalAlignment = HorizontalAlignment.Center;
            VerticalAlignment = VerticalAlignment.Center;
            Children.Add(_whole);
            Children.Add(_part);
        }

        public void Show(double size, double line, double fraction)
        {
            // In high contrast the two parts differ by more than their colour.
            var thin = Themes.HighContrast.On ? 1 : line;
            Width = Height = _part.Width = _part.Height = size;
            _whole.Width = _whole.Height = size - line + thin;
            (_whole.StrokeThickness, _part.StrokeThickness) = (thin, line);
            var radius = (size - line) / 2;
            // An arc cannot end where it starts.
            var angle = Math.Clamp(fraction, 0, 0.999) * 2 * Math.PI;
            var arc = new ArcSegment
            {
                Point = new(size / 2 + radius * Math.Sin(angle), size / 2 - radius * Math.Cos(angle)),
                Size = new(radius, radius), SweepDirection = SweepDirection.Clockwise, IsLargeArc = angle > Math.PI,
            };
            _part.Data = new PathGeometry { Figures = { new PathFigure { StartPoint = new(size / 2, line / 2), Segments = { arc } } } };
        }
    }
}
