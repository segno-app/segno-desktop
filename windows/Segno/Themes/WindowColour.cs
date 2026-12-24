using Segno.WinUI.Covers;
using Segno.WinUI.Imaging;
using DispatcherTimer = Segno.WinUI.Threading.DispatcherTimer;

namespace Segno.WinUI.Themes;

/// <summary>
/// The window's one colour, as the core gives it, with the cover for the backdrop. The colour never waits for the cover:
/// one that still has to be loaded fades in behind the page later. A change shows at once and fades; only while albums change quickly (DJ skips) it waits until one has stayed
/// 0.4 s. At start and with Windows' animations off it changes without a fade.
/// </summary>
public sealed class WindowColour
{
    private readonly DispatcherTimer _settle = new() { IsRepeating = false, Interval = AlbumTint.SettleQuick };
    private (AlbumTheme Theme, Bitmap? Cover) _wanted = (AlbumTheme.Brand, null);
    private DateTime _lastWish;
    private int _turn;

    public WindowColour()
    {
        _settle.Tick += (_, _) => Show(fade: true);
        HighContrast.Changed += OnHighContrast;
    }

    private void OnHighContrast()
    {
        ThemeService.Apply(Shown.Theme);
        Fades = false;
        Changed?.Invoke();
    }

    /// <summary>Its window closes.</summary>
    public void End()
    {
        // A cover still on its way comes too late.
        _turn++;
        _settle.Stop();
        HighContrast.Changed -= OnHighContrast;
    }

    public (AlbumTheme Theme, Bitmap? Cover) Shown { get; private set; } = (AlbumTheme.Brand, null);

    /// <summary>Whether the last change fades, the backdrop like the brushes.</summary>
    public bool Fades { get; private set; }

    public event Action? Changed;

    public async Task TakeAsync(Segno.Client.Colour colour, CoverLoader covers)
    {
        var turn = ++_turn;
        var theme = colour.Palette.ToTheme();
        var cover = colour.Cover is { } wanted ? covers.TryGet(wanted.Id, 192) : null;
        Want((theme, cover));
        if (cover is not null || colour.Cover is not { } missing) return;
        cover = await covers.LoadAsync(missing.Id, 192);
        if (cover is null || turn != _turn) return;
        _wanted = (theme, cover);
        // While albums change quickly the timer shows it.
        if (!_settle.IsEnabled) Show(AlbumTint.Animates);
    }

    private void Want((AlbumTheme Theme, Bitmap? Cover) wanted)
    {
        _wanted = wanted;
        var now = DateTime.UtcNow;
        var quick = now - _lastWish < AlbumTint.SettleQuick;
        _lastWish = now;
        _settle.Stop();
        if (Shown == (AlbumTheme.Brand, null) || !AlbumTint.Animates) Show(fade: false);
        else if (quick) _settle.Start();
        else Show(fade: true);
    }

    private void Show(bool fade)
    {
        if (_wanted == Shown) return;
        var coloured = _wanted.Theme != Shown.Theme;
        Shown = _wanted;
        Fades = fade;
        if (coloured) ThemeService.Apply(Shown.Theme, fade);
        Changed?.Invoke();
    }
}
