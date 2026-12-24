using System.Globalization;
using System.Runtime;
using System.Runtime.InteropServices;
using Segno.Core;

namespace Segno.WinUI.Services;

/// <summary>
/// How long this start took, in the log (`logs\segno.log`): milliseconds since Windows created the process at each
/// step, and how much of it went to compiling code (JIT). Two lines: "startup: window" once the first frame is drawn, and
/// "startup: ready" once Home (or the sign-in) shows. A long time before "main" is Windows loading the program (disk reads,
/// virus scans of its DLLs); a check of Segno.exe itself before the process exists is not in the numbers; a large "jit" is .NET compiling. <see cref="Mark"/> on the UI thread only.
/// "startup: files" and "startup: engine" follow (FileWarmup, the player engine), each once it is through.
/// </summary>
internal static class StartupTiming
{
    private static readonly DateTime Started = ProcessStart();
    private static readonly List<string> Steps = [];
    private static bool _done;
    private static bool _drawn;

    /// <summary>A step is reached; each name counts once, and none after "ready".</summary>
    public static void Mark(string step)
    {
        if (_done) return;
        var ms = (DateTime.UtcNow - Started).TotalMilliseconds;
        Steps.Add(string.Create(CultureInfo.InvariantCulture, $"{step} {ms:0}"));
    }

    /// <summary>The first frame is drawn (<see cref="FirstFrame"/>).</summary>
    public static void FirstFrameDrawn()
    {
        Mark("first frame");
        _drawn = true;
        Write("startup: window");
    }

    /// <summary>Home's albums (or the sign-in) are in place: the start is over.</summary>
    public static void Ready(string what)
    {
        if (_done) return;
        void OnRendered(object? sender, Microsoft.UI.Xaml.Media.RenderedEventArgs e)
        {
            // The frame in which the first content could be drawn, when the first frame of all is still to come.
            if (!_drawn) return;
            Microsoft.UI.Xaml.Media.CompositionTarget.Rendered -= OnRendered;
            if (_done) return;
            Mark(what);
            _done = true;
            Write("startup: ready");
            FileWarmup.Report(text => Log.Note($"startup: files: {text}"));
        }
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendered += OnRendered;
    }

    /// <summary>`--prepare` is through (the installer): its times go to the same log, as this is where a scan waits now.</summary>
    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    public static void Prepared()
    {
        Log.Start();
        Mark("prepared");
        Write("startup: installer");
        FileWarmup.Report(text => Log.Note($"startup: installer files: {text}"));
    }

    private static void Write(string line)
    {
        var jit = string.Create(CultureInfo.InvariantCulture,
            $"jit {JitInfo.GetCompilationTime().TotalMilliseconds:0} ms, {JitInfo.GetCompiledMethodCount()} methods");
        Log.Note($"{line}: ms since process start: {string.Join(", ", Steps)}; {jit}; build {BuildInfo.Commit}");
    }

    /// <summary>From Windows itself: .NET's Process class would load more files first.</summary>
    private static DateTime ProcessStart() =>
        GetProcessTimes(-1, out var created, out _, out _, out _) != 0 ? DateTime.FromFileTimeUtc(created) : DateTime.UtcNow;

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern int GetProcessTimes(nint process, out long created, out long exited, out long kernel, out long user);
}
