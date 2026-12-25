using System.Text.Json;
using Segno.Core;
using Microsoft.UI.Windowing;
using Windows.Graphics;

namespace Segno.WinUI;

/// The main window's size, position and maximised state, remembered across launches.
internal static class WindowPlacement
{
    internal sealed record Stored(int X, int Y, int Width, int Height, bool Maximized);

    /// <summary>Read by <see cref="StartWindow"/> as well.</summary>
    internal static string FilePath { get; } = Path.Combine(AppPaths.DataDirectory, "window-winui.json");

    private static readonly KeptFile Kept = new(FilePath);

    public static void Restore(AppWindow window, SizeInt32 minimum)
    {
        var stored = Kept.Read(text => JsonSerializer.Deserialize(text, Services.StoredJson.Default.Stored));
        if (stored is null || stored.Width < minimum.Width || stored.Height < minimum.Height)
        {
            if (StartWindow.Bounds is var (x, y, width, height)) window.MoveAndResize(new RectInt32(x, y, width, height));
            return;
        }
        var rect = new RectInt32(stored.X, stored.Y, stored.Width, stored.Height);
        // A position on a screen that is gone puts the window on the primary screen.
        var area = DisplayArea.GetFromRect(rect, DisplayAreaFallback.None);
        if (area is null) rect = rect with { X = 80, Y = 80 };
        window.MoveAndResize(rect);
        if (stored.Maximized && window.Presenter is OverlappedPresenter presenter) presenter.Maximize();
    }

    public static void Save(AppWindow window)
    {
        var presenter = window.Presenter as OverlappedPresenter;
        var maximized = presenter?.State == OverlappedPresenterState.Maximized;
        if (presenter?.State == OverlappedPresenterState.Minimized) return;
        var stored = new Stored(window.Position.X, window.Position.Y, window.Size.Width, window.Size.Height, maximized);
        try
        {
            Kept.Write(JsonSerializer.Serialize(stored, Services.StoredJson.Default.Stored));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            // Losing the window placement is harmless.
        }
    }
}
