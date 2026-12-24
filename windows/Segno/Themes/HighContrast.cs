using Microsoft.UI;
using Microsoft.UI.System;

namespace Segno.WinUI.Themes;

/// <summary>Whether Windows' high contrast is on: then the desktop's own colours apply (REQ-COL-08) and no album colours
/// anything.</summary>
public static class HighContrast
{
    private static ThemeSettings? _settings;
    private static bool _was;

    public static bool On => _settings?.HighContrast == true;

    /// <summary>It was turned on or off. What belongs to a window takes its handler off again: a window that is closed would
    /// stay in memory, and fail here before the one on the screen gets its turn.</summary>
    public static event Action? Changed;

    public static void Watch(WindowId window)
    {
        if (_settings is not null) _settings.Changed -= OnChanged;
        _settings = ThemeSettings.CreateForWindowId(window);
        _was = On;
        _settings.Changed += OnChanged;
    }

    private static void OnChanged(ThemeSettings sender, object e)
    {
        if (_was == On) return;
        _was = On;
        Changed?.Invoke();
    }
}
