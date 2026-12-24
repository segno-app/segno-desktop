using System.Diagnostics;
using System.Runtime.InteropServices;
using Segno.WinUI.Services;

namespace Segno.WinUI;

/// One app per user session: a second process with the same device token would fight the first over the lease.
/// The second start brings the running window to the front and exits; while the running one is
/// quitting (its window already hidden for its last seconds), it waits for it to end and then starts. A copy in another
/// folder takes neither commands nor the lock: a plain start says so, and ends.
internal sealed class SingleInstance : IDisposable
{
    private static readonly string MutexName = @"Local\Segno.WinUI.SingleInstance" + Segno.Core.AppPaths.InstallSuffix;
    private readonly Mutex _mutex;

    private SingleInstance(Mutex mutex) => _mutex = mutex;

    /// <summary>How long a start waits for a quitting app: its release, engine and flush take at most about 5 s.</summary>
    private static readonly TimeSpan QuitWait = TimeSpan.FromSeconds(10);

    /// <summary>
    /// This process is the one app; null when another runs. A command (a jump list item) goes to the running one; a
    /// plain start, an album or the mini player brings its window forward. While the running one has no window yet
    /// (starting) or is quitting (window hidden), this start waits up to 10 s for its window or for it to end.
    /// </summary>
    public static SingleInstance? Acquire(string? command)
    {
        var mutex = new Mutex(initiallyOwned: true, MutexName, out var createdNew);
        if (createdNew) return new SingleInstance(mutex);
        var deadline = DateTime.UtcNow + QuitWait;
        while (true)
        {
            if (!RunningIsQuitting(out var window) && window != IntPtr.Zero)
            {
                if (command is null || !WindowsShell.Send(window, command) || command.StartsWith(WindowsShell.AlbumArgument)
                    || command == WindowsShell.MiniPlayerArgument)
                    Activate(window);
                // The uninstaller removes files once this start returns: "quit" returns when the other one has ended.
                else if (command == WindowsShell.QuitArgument)
                    WaitForEnd(mutex);
                StartWindow.Close();
                mutex.Dispose();
                return null;
            }
            // The other one is quitting, which takes a few seconds: this start already shows.
            if (window != IntPtr.Zero && command is null) StartWindow.Show();
            try
            {
                if (mutex.WaitOne(TimeSpan.FromMilliseconds(250))) return new SingleInstance(mutex);
            }
            catch (AbandonedMutexException)
            {
                // The other one ended without letting go: this one owns it now.
                return new SingleInstance(mutex);
            }
            if (HeldByAnotherFolder())
            {
                StartWindow.Close();
                mutex.Dispose();
                if (command is null) MessageBox(IntPtr.Zero, "Segno is already running from another folder.", "Segno", MbInformationInFront);
                return null;
            }
            if (DateTime.UtcNow > deadline)
            {
                StartWindow.Close();
                mutex.Dispose();
                return null;
            }
        }
    }

    private static void WaitForEnd(Mutex mutex)
    {
        try
        {
            if (!mutex.WaitOne(QuitWait)) return;
        }
        catch (AbandonedMutexException)
        {
            // It ended without letting go.
        }
        mutex.ReleaseMutex();
    }

    /// <summary>The running app hides its window when it starts quitting. Found by its process: the window's title
    /// follows the song. Only a process of this very program counts: another install's takes no command.</summary>
    private static bool RunningIsQuitting(out IntPtr window)
    {
        window = IntPtr.Zero;
        using var self = Process.GetCurrentProcess();
        foreach (var other in Process.GetProcessesByName(self.ProcessName))
        {
            using (other)
            {
                if (other.Id == self.Id || !RunsThisProgram(other)) continue;
                window = FindTopWindow(other.Id);
                if (window != IntPtr.Zero) break;
            }
        }
        return window != IntPtr.Zero && !IsWindowVisible(window);
    }

    private static bool RunsThisProgram(Process other) => IsThisProgram(PathOf(other));

    private static bool IsThisProgram(string? path) =>
        string.Equals(path, Environment.ProcessPath, StringComparison.OrdinalIgnoreCase);

    private static string? PathOf(Process process)
    {
        try
        {
            return process.MainModule?.FileName;
        }
        catch (Exception exception) when (exception is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            // Ended meanwhile, or one this user may not look into.
            return null;
        }
    }

    /// <summary>No other process runs this program, but one runs an app from elsewhere: the lock is that one's.</summary>
    private static bool HeldByAnotherFolder()
    {
        var elsewhere = false;
        using var self = Process.GetCurrentProcess();
        foreach (var other in Process.GetProcessesByName(self.ProcessName))
        {
            using (other)
            {
                if (other.Id == self.Id || PathOf(other) is not { } path) continue;
                if (IsThisProgram(path)) return false;
                elsewhere = true;
            }
        }
        return elsewhere;
    }

    /// <summary>MB_ICONINFORMATION | MB_SETFOREGROUND.</summary>
    private const uint MbInformationInFront = 0x00010040;

    [DllImport("user32.dll", EntryPoint = "MessageBoxW", CharSet = CharSet.Unicode)]
    private static extern int MessageBox(IntPtr owner, string text, string caption, uint type);

    /// <summary>The process's main window, visible or hidden (Process.MainWindowHandle skips hidden ones).</summary>
    private static IntPtr FindTopWindow(int processId)
    {
        var found = IntPtr.Zero;
        EnumWindows((candidate, _) =>
        {
            GetWindowThreadProcessId(candidate, out var owner);
            if (owner != processId || GetWindow(candidate, GwOwner) != IntPtr.Zero) return true;
            var name = new System.Text.StringBuilder(64);
            GetClassName(candidate, name, name.Capacity);
            if (name.ToString() != "WinUIDesktopWin32WindowClass") return true;
            found = candidate;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    private const uint GwOwner = 4;

    private delegate bool EnumWindowsProc(IntPtr window, IntPtr data);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr data);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out int processId);

    [DllImport("user32.dll")]
    private static extern IntPtr GetWindow(IntPtr window, uint command);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int size);

    private static void Activate(IntPtr window)
    {
        if (IsIconic(window)) ShowWindow(window, SwRestore);
        SetForegroundWindow(window);
    }

    private bool _released;

    /// <summary>Lets go of the lock (on the thread that took it); a second call does nothing.</summary>
    public void Dispose()
    {
        if (_released) return;
        _released = true;
        _mutex.ReleaseMutex();
        _mutex.Dispose();
    }

    private const int SwRestore = 9;

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(IntPtr window);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShowWindow(IntPtr window, int command);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsIconic(IntPtr window);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsWindowVisible(IntPtr window);
}
