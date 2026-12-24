using System.Runtime.InteropServices;

namespace Segno.WinUI.Services;

/// <summary>
/// Opens every program file the way loading does, several at once. A virus scanner may hold each new, unsigned file for
/// seconds when it is first loaded, and loading takes one file after another, so a first start could
/// take most of a minute. Side by side the waits overlap, and while the window is built the files it comes to next are
/// already through. With nothing to wait for it costs a few milliseconds off the UI thread.
/// The installer runs `Segno.exe --prepare`, which does only this, so the wait falls into the installation.
/// Uses nothing outside .NET's core library: it must not itself wait for another file.
/// </summary>
internal static class FileWarmup
{
    public const string PrepareArgument = "--prepare";

    private const int Threads = 8;

    private static string[] _files = [];
    private static long[] _took = [];
    private static int _next = -1;
    private static int _running;
    private static long _start;
    private static long _end;
    private static Action<string>? _report;
    private static readonly Lock Gate = new();
    private static readonly ManualResetEventSlim Done = new();

    /// <summary>Starts the threads and returns.</summary>
    public static void Start()
    {
        _start = Environment.TickCount64;
        try
        {
            // The largest first: scanning them takes longest.
            var files = Directory.GetFiles(AppContext.BaseDirectory, "*.dll");
            var sizes = new long[files.Length];
            for (var i = 0; i < files.Length; i++) sizes[i] = -new FileInfo(files[i]).Length;
            Array.Sort(sizes, files);
            _files = files;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            _files = [];
        }
        _took = new long[_files.Length];
        _running = Threads;
        for (var i = 0; i < Threads; i++) new Thread(Work) { IsBackground = true, Name = "Segno file warm-up" }.Start();
    }

    /// <summary>`--prepare`: waits until every file was opened, at most <paramref name="limit"/>.</summary>
    public static void Wait(TimeSpan limit) => Done.Wait(limit);

    /// <summary>Hands over the result as text, now or (on another thread) once all files are through.</summary>
    public static void Report(Action<string> report)
    {
        lock (Gate)
        {
            if (!Done.IsSet)
            {
                _report = report;
                return;
            }
        }
        report(Describe());
    }

    private static void Work()
    {
        while (Interlocked.Increment(ref _next) is var index && index < _files.Length)
        {
            var from = Environment.TickCount64;
            Open(_files[index]);
            _took[index] = Environment.TickCount64 - from;
        }
        if (Interlocked.Decrement(ref _running) != 0) return;
        Action<string>? report;
        lock (Gate)
        {
            _end = Environment.TickCount64;
            Done.Set();
            report = _report;
        }
        report?.Invoke(Describe());
    }

    private static string Describe()
    {
        var order = new int[_files.Length];
        var keys = new long[_files.Length];
        long sum = 0;
        for (var i = 0; i < order.Length; i++)
        {
            order[i] = i;
            keys[i] = -_took[i];
            sum += _took[i];
        }
        Array.Sort(keys, order);
        var text = $"{_files.Length} files in {_end - _start} ms, one by one {sum} ms; slowest:";
        for (var i = 0; i < Math.Min(25, order.Length) && (i < 3 || _took[order[i]] >= 100); i++)
            text += $" {Path.GetFileName(_files[order[i]])} {_took[order[i]]}";
        return text;
    }

    /// <summary>Opens the file and maps it as a program image, as the loader does, without running anything in it.</summary>
    private static void Open(string path)
    {
        var file = CreateFile(path, GenericRead | GenericExecute, ShareReadDelete, IntPtr.Zero, OpenExisting, 0, IntPtr.Zero);
        if (file == new IntPtr(-1)) return;
        var section = CreateFileMapping(file, IntPtr.Zero, PageExecuteRead | SecImage, 0, 0, IntPtr.Zero);
        if (section != IntPtr.Zero) CloseHandle(section);
        CloseHandle(file);
    }

    private const uint GenericRead = 0x80000000, GenericExecute = 0x20000000, ShareReadDelete = 5, OpenExisting = 3;
    private const uint PageExecuteRead = 0x20, SecImage = 0x1000000;

    [DllImport("kernel32.dll", EntryPoint = "CreateFileW", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern IntPtr CreateFile(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll", EntryPoint = "CreateFileMappingW", ExactSpelling = true)]
    private static extern IntPtr CreateFileMapping(IntPtr file, IntPtr security, uint protect, uint sizeHigh, uint sizeLow, IntPtr name);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern int CloseHandle(IntPtr handle);
}
