using System.ComponentModel;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.UI;

namespace Segno.WinUI.Views;

/// <summary>The Play on button, in the player bar and in the title bar while Now Playing is open.</summary>
public sealed class DeviceButtons
{
    private readonly PlaybackViewModel _playback;
    private readonly Button _playOn;
    private readonly FrameworkElement _volume;
    private readonly bool _inTitleBar;
    private double? _width;
    private bool _compact;

    /// <param name="menu">Where its menu opens.</param>
    /// <param name="volume">Gives its place to the Play on button while another device plays.</param>
    /// <param name="width">Of the Play on button then; without it, as wide as the device's name.</param>
    /// <param name="inTitleBar">There it has the white of the buttons beside it, in the player bar the bar's ink.</param>
    public DeviceButtons(ShellViewModel shell, Button playOn, FlyoutPlacementMode menu, FrameworkElement volume, double? width = null,
        bool inTitleBar = false)
    {
        (_playback, _playOn, _volume, _width, _inTitleBar) = (shell.Playback, playOn, volume, width, inTitleBar);
        playOn.Click += (_, _) => BarFlyouts.ShowPlayOn(playOn, shell, menu);
        _playback.PropertyChanged += OnPlaybackChanged;
        playOn.Loaded += (_, _) =>
        {
            _shown = null;
            Show();
        };
        Show();
    }

    // What the button shows now: every change in playback raises the properties (a volume drag many times a second),
    // and it is built again only when this differs.
    private (bool Following, string Glyph, string Name, bool Playing, bool Offline)? _shown;

    /// <summary>Another device shows only its dot and glyph: there is no room for the name.</summary>
    public bool Compact
    {
        get => _compact;
        set
        {
            if (value == _compact) return;
            _compact = value;
            _shown = null;
            Show();
        }
    }

    /// <summary>Of the Play on button while another device plays.</summary>
    public double? Width
    {
        get => _width;
        set
        {
            if (value == _width) return;
            _width = value;
            _shown = null;
            Show();
        }
    }

    private void OnPlaybackChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(PlaybackViewModel.IsElsewhere) or nameof(PlaybackViewModel.FollowedGlyph)
            or nameof(PlaybackViewModel.FollowedName) or nameof(PlaybackViewModel.FollowedPlaying)
            or nameof(PlaybackViewModel.FollowedOffline) or nameof(PlaybackViewModel.ThisDeviceGlyph))
            Show();
    }

    /// <summary>
    /// The Play on button: only this PC's glyph while the music plays here. While another device holds it, that device's glyph and name with a dot, on the album colour while it
    /// plays (fill 14 %, edge 28 %, a glowing dot), neutral while paused (white 7 % / 13 %, a grey dot), faint with a
    /// hollow ring while it is offline (as the device pill on the Mac). The album colours are
    /// ThemeService's live PlayOn* brushes, never a colour copied here: a copy would keep an earlier album's colour when
    /// the album changes on the other device.
    /// </summary>
    private void Show()
    {
        var following = _playback.IsElsewhere;
        // On its way back, the music has no other device any more, and the button stays as it was until it plays.
        if (following && !_playback.IsFollowing) return;
        var shown = following
            ? (true, _playback.FollowedGlyph, _playback.FollowedName, _playback.FollowedPlaying, _playback.FollowedOffline)
            : (false, _playback.ThisDeviceGlyph, "This PC", false, false);
        if (_shown == shown) return;
        _shown = shown;
        var (_, glyph, name, playing, offline) = shown;
        AutomationProperties.SetName(_playOn, _playback.OutputTip);
        if (!following)
        {
            Chip(_playOn, glyph, null, null, null, _inTitleBar ? "InkBrush" : "InkBarBrush");
            _playOn.MinWidth = 32;
            _volume.Visibility = Visibility.Visible;
            return;
        }
        if (_playOn.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is Control { FocusState: not FocusState.Unfocused } focused && IsWithin(focused, _volume))
            _playOn.Focus(focused.FocusState);
        _volume.Visibility = Visibility.Collapsed;
        var plate = playing ? ("PlayOnPlateBrush", "PlayOnEdgeBrush") : offline ? ("PaneBrush", "LineSoftBrush") : ("PlateStrongBrush", "EdgeBrush");
        var dot = new Ellipse { Width = 6, Height = 6, VerticalAlignment = VerticalAlignment.Center };
        if (offline)
        {
            dot.Stroke = Res.Brush("InkOffBrush");
            dot.StrokeThickness = 1.5;
        }
        else
        {
            dot.Fill = Res.Brush(playing ? "AlbumAccentBrush" : "InkOffBrush");
        }
        var dotHost = new Grid { VerticalAlignment = VerticalAlignment.Center };
        if (playing)
            dotHost.Children.Add(new Ellipse { Width = 12, Height = 12, Fill = Res.Brush("PlayOnHaloBrush"), Margin = new Thickness(-3) });
        dotHost.Children.Add(dot);
        // Of a fixed width, 60 are for the edge, the padding, the dot and the glyph with their gaps.
        Chip(_playOn, glyph, _compact ? "" : name, plate, dotHost, offline ? "InkQuietBrush" : _inTitleBar ? "InkBrush" : "InkBarBrush", most: _width - 60 ?? 100);
        if (_width is { } width) _playOn.Width = width;
        _playOn.MinWidth = 68;
    }

    internal static bool IsWithin(DependencyObject? element, DependencyObject part)
    {
        while (element is not null && element != part) element = VisualTreeHelper.GetParent(element);
        return element is not null;
    }

    /// <summary>
    /// A bar button with a glyph and maybe a name: 32 tall, 4 px corners, padding 0 10, gap 8, 13 px text;
    /// the glyph whole in a 16 px box. A plate (fill, edge) marks it active.
    /// </summary>
    internal static void Chip(Button button, string glyph, string? text, (string Fill, string Edge)? plate, UIElement? lead, string ink = "InkBarBrush",
        FrameworkElement? icon = null, double most = 100)
    {
        button.Height = 32;
        button.CornerRadius = new CornerRadius(4);
        button.Background = plate is { } fill ? Res.Brush(fill.Fill) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        button.BorderBrush = plate is { } edge ? Res.Brush(edge.Edge) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        button.BorderThickness = new Thickness(1);
        icon ??= new FontIcon { Glyph = glyph, FontSize = 16, Width = 16, Height = 16, Foreground = Res.Brush(ink == "InkBarBrush" ? "InkBarGlyphBrush" : ink) };
        if (string.IsNullOrEmpty(text) && lead is null)
        {
            button.Width = 32;
            button.Padding = new Thickness(0);
            button.Content = icon;
            return;
        }
        button.Width = double.NaN;
        button.Padding = new Thickness(10, 0, 10, 0);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (lead is not null) row.Children.Add(lead);
        row.Children.Add(icon);
        if (!string.IsNullOrEmpty(text)) row.Children.Add(new TextBlock
        {
            Text = text, FontSize = 13, MaxWidth = most, TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center, Foreground = Res.Brush(ink),
        });
        button.Content = row;
    }
}
