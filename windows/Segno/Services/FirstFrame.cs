using Segno.WinUI.Threading;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Media;
using DispatcherTimer = Segno.WinUI.Threading.DispatcherTimer;

namespace Segno.WinUI.Services;

/// <summary>
/// Work that need not hold up the window: it runs once the first frame is drawn, in the order it was asked for (at the
/// latest after three seconds, for a window that starts minimised and draws nothing). Afterwards it runs at once.
/// UI thread only.
/// </summary>
internal static class FirstFrame
{
    private static readonly Queue<Action> Waiting = [];
    private static DispatcherTimer? _latest;
    private static bool _passed;

    public static bool HasPassed => _passed;

    /// <summary>Called once, before the window exists.</summary>
    public static void Watch()
    {
        CompositionTarget.Rendered += OnRendered;
        _latest = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3), IsRepeating = false };
        _latest.Tick += (_, _) => Pass();
        _latest.Start();
    }

    public static void Then(Action action)
    {
        if (_passed) action();
        else Waiting.Enqueue(action);
    }

    private static readonly Queue<Action> Later = [];
    private static DispatcherTimer? _later;

    /// <summary>Work that nothing on screen needs and that holds up the UI thread for a moment (Windows' shell, views that
    /// are still covered): once the start is over, in the order it was asked for, with room in between for the page and
    /// the pointer. After that it runs at once.</summary>
    public static void Afterwards(Action action)
    {
        if (_over)
        {
            action();
            return;
        }
        Later.Enqueue(action);
        if (_later is not null) return;
        _later = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(1200) };
        _later.Tick += (_, _) =>
        {
            _later.Interval = TimeSpan.FromMilliseconds(200);
            if (Later.TryDequeue(out var next)) Dispatcher.UIThread.Run(next);
            else
            {
                _later.Stop();
                _over = true;
            }
        };
        Then(_later.Start);
    }

    private static bool _over;

    /// <summary>As <see cref="Then"/>, to be awaited on the UI thread.</summary>
    public static Task Passed()
    {
        if (_passed) return Task.CompletedTask;
        var passed = new TaskCompletionSource();
        Then(passed.SetResult);
        return passed.Task;
    }

    private static void OnRendered(object? sender, RenderedEventArgs e)
    {
        StartupTiming.FirstFrameDrawn();
        // After the frame is on screen and what is already queued has run.
        Dispatcher.UIThread.Post(Pass, DispatcherQueuePriority.Low);
        CompositionTarget.Rendered -= OnRendered;
    }

    private static void Pass()
    {
        if (_passed) return;
        _passed = true;
        _latest?.Stop();
        // Each by itself: one that fails does not keep the rest from running.
        while (Waiting.TryDequeue(out var next)) Dispatcher.UIThread.Run(next);
    }
}
