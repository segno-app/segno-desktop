using Segno.WinUI.Controls;
using DispatcherTimer = Segno.WinUI.Threading.DispatcherTimer;

namespace Segno.WinUI.Services;

/// <summary>
/// The start window stays until the page behind it is complete, its covers included, so that empty tiles are not seen for a
/// moment. When that takes long, the main window shows as it is and fills. UI thread only.
/// </summary>
internal static class StartCurtain
{
    /// <summary>After the first frame. A start with everything at hand needs less than half a second from there.</summary>
    private static readonly TimeSpan Longest = TimeSpan.FromSeconds(2);

    private static IntPtr _window;

    /// <summary>The main window cannot be seen yet.</summary>
    public static bool IsDown { get; private set; }

    /// <summary>For the first window of a start.</summary>
    public static void Lower(IntPtr window)
    {
        (_window, IsDown) = (window, true);
        StartWindow.Cover(window);
        FirstFrame.Then(() => DispatcherTimer.RunOnce(Raise, Longest));
    }

    /// <summary>The page has its content, or says why not. Its covers may still be on their way.</summary>
    public static async void PageIsReady(string page)
    {
        StartupTiming.Mark(page);
        if (IsDown)
        {
            // Laid out, the covers have asked for their pictures.
            await UiPause.NextFrame();
            StartupTiming.Mark("laid out");
            while (IsDown && CoverImage.Waiting > 0) await UiPause.NextFrame();
            StartupTiming.Mark("covers");
            await UiPause.NextFrame();
            Raise();
        }
        StartupTiming.Ready("complete");
    }

    private static void Raise()
    {
        if (!IsDown) return;
        IsDown = false;
        StartWindow.Reveal(_window);
        StartupTiming.Mark("shown");
    }
}
