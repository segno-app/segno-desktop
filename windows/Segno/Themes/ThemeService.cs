using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

using Segno.WinUI.Views;

namespace Segno.WinUI.Themes;

/// <summary>
/// Puts the window's album theme into the colours every view reads (one album colours everything at once,
/// the player bar included): the SystemAccentColor family and the AccentFillColor brushes the stock controls use
/// (accent buttons, sliders, rating, selection marker, toggles, links), with hover and pressed steps derived from
/// Segno's `raw` in OKLCH (<see cref="Oklch"/>), and the app's own Album* brushes. Strengths come from
/// <see cref="AlbumTint"/> only. A high-contrast theme keeps the system colours.
/// </summary>
public static class ThemeService
{
    private static readonly Color Neutral = Colour.Parse("#9A9A9A");
    private static readonly Color White = Colour.Parse("#FFFFFF");

    private static readonly string[] AccentKeys = ["ToggleSwitchFillOn", "ToggleSwitchStrokeOn", "CheckBoxCheckBackgroundFillChecked", "CheckBoxCheckBackgroundStrokeChecked", "CheckBoxCheckBackgroundFillIndeterminate", "CheckBoxCheckBackgroundStrokeIndeterminate", "RadioButtonOuterEllipseCheckedFill", "RadioButtonOuterEllipseCheckedStroke", "SliderThumbBackground", "SliderTrackValueFill", "ProgressBarForeground", "ProgressRingForegroundThemeBrush", "ListViewItemSelectionIndicatorBrush", "GridViewItemSelectionIndicatorBrush", "ComboBoxItemPillFillBrush", "ListBoxItemSelectionIndicatorBrush"];
    private static readonly string[] HoverKeys = ["ToggleSwitchFillOnPointerOver", "ToggleSwitchStrokeOnPointerOver", "CheckBoxCheckBackgroundFillCheckedPointerOver", "CheckBoxCheckBackgroundStrokeCheckedPointerOver", "CheckBoxCheckBackgroundFillIndeterminatePointerOver", "CheckBoxCheckBackgroundStrokeIndeterminatePointerOver", "RadioButtonOuterEllipseCheckedFillPointerOver", "RadioButtonOuterEllipseCheckedStrokePointerOver", "SliderThumbBackgroundPointerOver", "SliderTrackValueFillPointerOver", "ListViewItemSelectionIndicatorPointerOverBrush"];
    private static readonly string[] PressedKeys = ["ToggleSwitchFillOnPressed", "ToggleSwitchStrokeOnPressed", "CheckBoxCheckBackgroundFillCheckedPressed", "CheckBoxCheckBackgroundStrokeCheckedPressed", "CheckBoxCheckBackgroundFillIndeterminatePressed", "CheckBoxCheckBackgroundStrokeIndeterminatePressed", "RadioButtonOuterEllipseCheckedFillPressed", "RadioButtonOuterEllipseCheckedStrokePressed", "SliderThumbBackgroundPressed", "SliderTrackValueFillPressed", "ListViewItemSelectionIndicatorPressedBrush"];
    private static readonly string[] OnAccentKeys = ["ToggleSwitchKnobFillOn", "ToggleSwitchKnobFillOnPointerOver", "ToggleSwitchKnobFillOnPressed", "CheckBoxCheckGlyphForegroundChecked", "CheckBoxCheckGlyphForegroundCheckedPointerOver", "CheckBoxCheckGlyphForegroundCheckedPressed", "CheckBoxCheckGlyphForegroundIndeterminate", "RadioButtonCheckGlyphFill", "RadioButtonCheckGlyphFillPointerOver", "RadioButtonCheckGlyphFillPressed"];
    private static readonly string[] TextKeys = ["HyperlinkButtonForeground", "HyperlinkForeground"];

    /// <summary>Fills <paramref name="stars"/> in the album colour (Segno §6.7: `raw` fills ▶ glyphs, stars and the seek bar), fading
    /// with it. RatingControl looks its brushes up on itself and then in WinUI's own dictionary, whose accent brush keeps
    /// the start-up colour, so the live Album* brushes go into the control's resources. The stars up to the pointer have the
    /// same colour; on an unrated album WinUI's own is a white of 4 % that nobody sees.</summary>
    public static void TintStars(Microsoft.UI.Xaml.Controls.RatingControl stars)
    {
        foreach (var state in new[] { "Selected", "PointerOverSelected", "PointerOverPlaceholder", "PointerOverUnselected" })
            stars.Resources[$"RatingControl{state}Foreground"] = Res.Brush("AlbumAccentBrush");
    }

    /// <summary>Sets the theme; with <paramref name="fade"/> the brushes go from the colours on screen now to the new ones over
    /// <see cref="AlbumTint.Fade"/>, else at once.</summary>
    public static void Apply(AlbumTheme theme, bool fade = false)
    {
        if (HighContrast.On) return;
        var accent = Colour.Mix(Neutral, theme.Raw, AlbumTint.Accent);
        var hover = Oklch.Lighten(accent, AlbumTint.HoverLightness);
        var pressed = Oklch.Lighten(accent, AlbumTint.PressedLightness);
        var link = Colour.Mix(White, theme.Text, AlbumTint.Links);
        // Text selection: WinUI draws selected text white, so the highlight is the accent darkened until white reads on it.
        var selection = Contrast.ForWhiteText(accent);

        // Every step of the Windows accent is the album's: WinUI's accent button reads Light1/2/3 and the
        // AccentFillColor brushes for rest, hover and press; leaving any on the Windows blue shows a third colour.
        var resources = Application.Current.Resources;
        resources["SystemAccentColor"] = accent;
        resources["SystemAccentColorLight1"] = hover;
        resources["SystemAccentColorLight2"] = accent;
        resources["SystemAccentColorLight3"] = link;
        resources["SystemAccentColorDark1"] = pressed;
        resources["SystemAccentColorDark2"] = pressed;
        resources["SystemAccentColorDark3"] = pressed;
        var dark = (ResourceDictionary)resources.ThemeDictionaries["Dark"];
        foreach (var key in AccentKeys.Concat(HoverKeys).Concat(PressedKeys).Concat(OnAccentKeys).Concat(TextKeys))
            if (!dark.ContainsKey(key)) dark[key] = new SolidColorBrush();
        var targets = new List<(SolidColorBrush Brush, Color To)>();
        void SetBrush(ResourceDictionary dictionary, string key, Color colour)
        {
            if (dictionary.TryGetValue(key, out var value) && value is SolidColorBrush brush) targets.Add((brush, colour));
        }
        SetBrush(dark, "AccentFillColorDefaultBrush", accent);
        SetBrush(dark, "AccentFillColorSecondaryBrush", hover);
        SetBrush(dark, "AccentFillColorTertiaryBrush", pressed);
        SetBrush(dark, "TextOnAccentFillColorPrimaryBrush", theme.OnAccent);
        SetBrush(dark, "TextOnAccentFillColorSecondaryBrush", Colour.WithOpacity(theme.OnAccent, 0.7));
        SetBrush(dark, "AccentTextFillColorPrimaryBrush", link);
        SetBrush(dark, "AccentTextFillColorSecondaryBrush", link);
        SetBrush(dark, "AccentTextFillColorTertiaryBrush", hover);
        SetBrush(dark, "AlbumAccentBrush", accent);
        SetBrush(dark, "AlbumAccentHoverBrush", hover);
        SetBrush(dark, "AlbumAccentPressedBrush", pressed);
        SetBrush(dark, "AlbumOnAccentBrush", theme.OnAccent);
        SetBrush(dark, "AlbumTextBrush", link);
        SetBrush(dark, "AccentFillColorSelectedTextBackgroundBrush", selection);
        SetBrush(dark, "TextControlSelectionHighlightColor", selection);
        // Stock controls' own keys, made above: WinUI's dictionary would keep the start-up colour for them.
        foreach (var key in AccentKeys) SetBrush(dark, key, accent);
        foreach (var key in HoverKeys) SetBrush(dark, key, hover);
        foreach (var key in PressedKeys) SetBrush(dark, key, pressed);
        foreach (var key in OnAccentKeys) SetBrush(dark, key, theme.OnAccent);
        foreach (var key in TextKeys) SetBrush(dark, key, link);
        // The same keys in WinUI's own dictionary (XamlControlsResources), which stock control templates read first:
        // without this a ToggleSwitch keeps the start-up colour while its hover (a colour resource) follows.
        foreach (var merged in resources.MergedDictionaries)
        foreach (var name in new[] { "Dark", "Default" })
        {
            if (!merged.ThemeDictionaries.TryGetValue(name, out var found) || found is not ResourceDictionary stock) continue;
            foreach (var key in AccentKeys.Append("AccentFillColorDefaultBrush")) SetBrush(stock, key, accent);
            foreach (var key in HoverKeys.Append("AccentFillColorSecondaryBrush")) SetBrush(stock, key, hover);
            foreach (var key in PressedKeys.Append("AccentFillColorTertiaryBrush")) SetBrush(stock, key, pressed);
            foreach (var key in OnAccentKeys.Append("TextOnAccentFillColorPrimaryBrush")) SetBrush(stock, key, theme.OnAccent);
            foreach (var key in TextKeys.Append("AccentTextFillColorPrimaryBrush")) SetBrush(stock, key, link);
            SetBrush(stock, "AccentFillColorSelectedTextBackgroundBrush", selection);
            SetBrush(stock, "TextControlSelectionHighlightColor", selection);
        }
        // Play on while another device plays: plate, edge and the dot's halo, tweened with the rest so the
        // button never keeps an earlier album's colour.
        SetBrush(dark, "PlayOnPlateBrush", Colour.WithOpacity(accent, 0.14));
        SetBrush(dark, "PlayOnEdgeBrush", Colour.WithOpacity(accent, 0.28));
        SetBrush(dark, "PlayOnHaloBrush", Colour.WithOpacity(accent, 0.35));

        Tween(targets, fade);

    }

    private static readonly System.Diagnostics.Stopwatch Clock = new();
    private static (SolidColorBrush Brush, Color From, Color To)[] _tween = [];

    /// <summary>
    /// Moves the brushes to their new colours, per frame while fading. A new change mid-fade starts from the colours on
    /// screen now, so nothing jumps.
    /// </summary>
    private static void Tween(List<(SolidColorBrush Brush, Color To)> targets, bool fade)
    {
        if (!fade)
        {
            StopTween();
            foreach (var (brush, to) in targets) brush.Color = to;
            return;
        }
        _tween = targets.Select(t => (t.Brush, t.Brush.Color, t.To)).ToArray();
        Clock.Restart();
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendering -= OnFrame;
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendering += OnFrame;
    }

    private static void OnFrame(object? sender, object e)
    {
        var t = Math.Min(1, Clock.Elapsed / AlbumTint.Fade);
        var k = AlbumTint.Ease(t);
        foreach (var (brush, from, to) in _tween) brush.Color = Colour.Mix(from, to, k);
        if (t >= 1) StopTween();
    }

    private static void StopTween()
    {
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendering -= OnFrame;
        _tween = [];
    }
}
