using Microsoft.UI.Dispatching;

namespace Segno.WinUI.Threading;

/// <summary>The UI thread's queue, set once by <see cref="App"/> before anything posts to it.</summary>
public static class Dispatcher
{
    public static UiThread UIThread { get; } = new();
}

public sealed class UiThread
{
    private DispatcherQueue? _queue;

    /// <summary>The window is about to close: from now on no timer, posted action or awaited result runs. Whatever they
    /// would show is gone, and setting it would end the app with an error.</summary>
    public bool Ended { get; private set; }

    /// <summary>Call right before the last window closes, with everything else done.</summary>
    public void End() => Ended = true;

    public DispatcherQueue Queue => _queue ?? throw new InvalidOperationException("The UI thread's queue is not set yet.");

    public void Initialize(DispatcherQueue queue) => _queue = queue;

    public void Post(Action action, DispatcherQueuePriority priority = DispatcherQueuePriority.Normal) =>
        Queue.TryEnqueue(priority, () => Run(action));

    /// <summary>Runs <paramref name="action"/> unless the UI has ended. An exception would otherwise leave a queue
    /// callback and end the process without a line in the log.</summary>
    public void Run(Action action)
    {
        if (Ended) return;
        try
        {
            action();
        }
        catch (Exception error)
        {
            Services.UnhandledErrors.Posted(error);
        }
    }
}

/// <summary>
/// A timer on the UI thread. The constructor with a callback starts it at once; <see cref="RunOnce"/> fires once.
/// It listens to Windows' timer only while it runs. The two hold each other then, in a way .NET's garbage collector cannot
/// see through: listening longer would keep the timer for good, and with it whoever has it, such as a page with all its
/// covers.
/// </summary>
public sealed class DispatcherTimer
{
    private readonly DispatcherQueueTimer _timer;
    private bool _listens;

    public DispatcherTimer()
    {
        _timer = Dispatcher.UIThread.Queue.CreateTimer();
        _timer.IsRepeating = true;
    }

    private void OnTick(DispatcherQueueTimer sender, object args)
    {
        // Before the callback, which may start it again.
        if (Dispatcher.UIThread.Ended || !IsRepeating) Stop();
        Dispatcher.UIThread.Run(() => Tick?.Invoke(this, EventArgs.Empty));
    }

    public DispatcherTimer(TimeSpan interval, EventHandler callback) : this()
    {
        Interval = interval;
        Tick += callback;
        Start();
    }

    public event EventHandler? Tick;

    public TimeSpan Interval { get => _timer.Interval; set => _timer.Interval = value; }

    public bool IsRepeating { get => _timer.IsRepeating; set => _timer.IsRepeating = value; }

    public bool IsEnabled
    {
        get => _timer.IsRunning;
        set
        {
            if (value) Start();
            else Stop();
        }
    }

    public void Start()
    {
        if (!_listens) _timer.Tick += OnTick;
        _listens = true;
        _timer.Start();
    }

    public void Stop()
    {
        _timer.Stop();
        if (_listens) _timer.Tick -= OnTick;
        _listens = false;
    }

    public static void RunOnce(Action action, TimeSpan delay)
    {
        var timer = new DispatcherTimer { Interval = delay, IsRepeating = false };
        timer.Tick += (_, _) => action();
        timer.Start();
    }
}

/// <summary>Brings awaited results back to the UI thread, as WinUI's own context does, until <see cref="UiThread.End"/>.</summary>
public sealed class UiSynchronizationContext(DispatcherQueue queue) : SynchronizationContext
{
    public override void Post(SendOrPostCallback d, object? state) =>
        queue.TryEnqueue(() => Dispatcher.UIThread.Run(() => d(state)));

    public override void Send(SendOrPostCallback d, object? state) => throw new NotSupportedException("Send not supported");

    public override SynchronizationContext CreateCopy() => new UiSynchronizationContext(queue);
}
