using Segno.WinUI.Threading;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Services;

/// <summary>Splits long work on the UI thread, so that the window draws and answers in between.</summary>
internal static class UiPause
{
    /// <summary>Goes on once what was done so far is on screen; without a frame (a minimised window) after 100 ms.</summary>
    public static Task NextFrame()
    {
        var next = new TaskCompletionSource();
        void OnRendered(object? sender, RenderedEventArgs e)
        {
            CompositionTarget.Rendered -= OnRendered;
            Dispatcher.UIThread.Post(() => next.TrySetResult(), DispatcherQueuePriority.Low);
        }
        CompositionTarget.Rendered += OnRendered;
        DispatcherTimer.RunOnce(() =>
        {
            CompositionTarget.Rendered -= OnRendered;
            next.TrySetResult();
        }, TimeSpan.FromMilliseconds(100));
        return next.Task;
    }
}
