using System.Runtime.InteropServices;
using Segno.Core;

namespace Segno.WinUI;

/// <summary>
/// What shows from the first moment of a start until the main window has its first picture: a plain window in the main
/// window's place, with the app's mark and a moving bar. WinUI needs several hundred milliseconds before it can draw, on a
/// computer that loads it for the first time several seconds.
/// The main window stays cloaked meanwhile (<see cref="Cover"/>): a WinUI window is black until its first frame.
/// Runs on its own thread, and uses nothing outside .NET's core library: it must not itself wait for another file.
/// </summary>
internal static class StartWindow
{
    /// <summary>As the main window's own (MainWindow.xaml).</summary>
    private const int Ground = 0x0D0B09, Track = 0x2A2725, Accent = 0x9C9447;

    private const int DefaultWidth = 1280, DefaultHeight = 800, Mark = 72, BarWidth = 168, BarHeight = 3, BarRound = 1400;

    // Kept: Windows calls it as long as the window lives.
    private static readonly WindowProc Proc = OnMessage;
    private static readonly ManualResetEventSlim Made = new();
    private static IntPtr _window, _icon;
    private static bool _asked, _maximized, _still;
    private static long _since;

    /// <summary>Shows it, once. Not where Windows was asked to start the app minimised or the like.</summary>
    public static void Show()
    {
        if (_asked || StartsOtherwise()) return;
        _asked = true;
        new Thread(Run) { IsBackground = true, Name = "Segno start window" }.Start();
    }

    /// <summary>The main window is about to show: it stays invisible, though Windows and WinUI treat it as shown, until
    /// <see cref="Reveal"/>.</summary>
    public static void Cover(IntPtr main)
    {
        if (!StartsOtherwise()) Cloak(main, true);
    }

    /// <summary>The main window has its first picture: it takes this one's place.</summary>
    public static void Reveal(IntPtr main)
    {
        var window = Window;
        // Only from here: whoever went to another program meanwhile stays there.
        var inFront = window != IntPtr.Zero && GetForegroundWindow() == window;
        Cloak(main, false);
        if (inFront) SetForegroundWindow(main);
        Close();
    }

    /// <summary>Goes without a main window to take its place.</summary>
    public static void Close()
    {
        if (Window is var window && window != IntPtr.Zero) PostMessage(window, WmEnd, 0, 0);
    }

    /// <summary>Where it stands, for a main window that has no place of its own yet.</summary>
    public static (int X, int Y, int Width, int Height)? Bounds =>
        Window is var window && window != IntPtr.Zero && GetWindowRect(window, out var r) != 0
            ? (r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top) : null;

    private static IntPtr Window
    {
        get
        {
            if (!_asked) return IntPtr.Zero;
            Made.Wait(2000);
            return _window;
        }
    }

    private static void Run()
    {
        try
        {
            Make();
        }
        finally
        {
            Made.Set();
        }
        if (_window == IntPtr.Zero) return;
        while (GetMessage(out var message, IntPtr.Zero, 0, 0) > 0) DispatchMessage(message);
        _window = IntPtr.Zero;
    }

    private static unsafe void Make()
    {
        var module = GetModuleHandle(null);
        var name = "SegnoStart";
        fixed (char* text = name)
        {
            var kind = new WindowClass
            {
                Size = (uint)sizeof(WindowClass), Proc = Marshal.GetFunctionPointerForDelegate(Proc), Instance = module,
                Cursor = LoadCursor(IntPtr.Zero, IdcAppStarting), Name = (IntPtr)text,
            };
            if (RegisterClassEx(kind) == 0) return;
            var (x, y, width, height) = Place();
            // The styles of the main window, so that shadow, edges and the maximised size are the same.
            _window = CreateWindowEx(0, name, AppPaths.Title, WsThickFrame | WsCaption | WsMinimizeBox | WsMaximizeBox | WsClipChildren,
                x, y, width, height, IntPtr.Zero, IntPtr.Zero, module, IntPtr.Zero);
        }
        if (_window == IntPtr.Zero) return;
        var file = Path.Combine(AppContext.BaseDirectory, "Assets", "Segno.ico");
        var size = Scaled(Mark);
        _icon = LoadImage(IntPtr.Zero, file, ImageIcon, size, size, LoadFromFile);
        // The taskbar and Alt+Tab.
        SendMessage(_window, WmSetIcon, 0, LoadImage(IntPtr.Zero, file, ImageIcon, 16, 16, LoadFromFile));
        SendMessage(_window, WmSetIcon, 1, LoadImage(IntPtr.Zero, file, ImageIcon, 32, 32, LoadFromFile));
        // Windows' "Animation effects" off: the bar stands still.
        _still = SystemParametersInfo(SpiGetClientAreaAnimation, 0, out var animates, 0) != 0 && animates == 0;
        _since = Environment.TickCount64;
        // Takes the new top edge (WM_NCCALCSIZE) before it shows.
        SetWindowPos(_window, IntPtr.Zero, 0, 0, 0, 0, SwpNoSize | SwpNoMove | SwpNoZOrder | SwpNoActivate | SwpFrameChanged);
        ShowWindow(_window, _maximized ? SwShowMaximized : SwShow);
        UpdateWindow(_window);
        SetForegroundWindow(_window);
        if (!_still) SetTimer(_window, 1, 15, IntPtr.Zero);
    }

    /// <summary>The place WindowPlacement kept, by its rules; else the size of a first start.</summary>
    private static (int, int, int, int) Place()
    {
        var scale = GetDpiForSystem() / 96.0;
        var first = (CwUseDefault, CwUseDefault, (int)(DefaultWidth * scale), (int)(DefaultHeight * scale));
        string text;
        try
        {
            text = File.ReadAllText(WindowPlacement.FilePath);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return first;
        }
        if (Number(text, "X") is not { } x || Number(text, "Y") is not { } y || Number(text, "Width") is not { } width
            || Number(text, "Height") is not { } height) return first;
        if (width < MainWindow.MinimumWidth * scale || height < MainWindow.MinimumHeight * scale) return first;
        _maximized = text.Contains("\"Maximized\":true");
        var place = new Rect { Left = x, Top = y, Right = x + width, Bottom = y + height };
        return MonitorFromRect(place, 0) == IntPtr.Zero ? (80, 80, width, height) : (x, y, width, height);
    }

    /// <summary>A number of our own small file: System.Text.Json would be another file to load.</summary>
    private static int? Number(string json, string name)
    {
        var at = json.IndexOf($"\"{name}\":", StringComparison.Ordinal);
        if (at < 0) return null;
        at += name.Length + 3;
        var end = at;
        while (end < json.Length && (char.IsAsciiDigit(json[end]) || json[end] == '-')) end++;
        return int.TryParse(json.AsSpan(at, end - at), out var number) ? number : null;
    }

    private static nint OnMessage(IntPtr window, uint message, nint wide, nint @long)
    {
        switch (message)
        {
            case WmNcCalcSize when wide != 0:
                // No caption: the picture reaches the top, as the main window's does.
                var top = Marshal.ReadInt32(@long, 4);
                DefWindowProc(window, message, wide, @long);
                if (IsZoomed(window) != 0) top += GetSystemMetrics(SmCySizeFrame) + GetSystemMetrics(SmCxPaddedBorder);
                Marshal.WriteInt32(@long, 4, top);
                return 0;
            case WmEraseBackground:
                return 1;
            case WmTimer:
                InvalidateRect(window, IntPtr.Zero, 0);
                return 0;
            case WmPaint:
                Paint(window);
                return 0;
            // It goes by itself in a moment.
            case WmClose:
                return 0;
            case WmEnd:
                DestroyWindow(window);
                return 0;
            case WmDestroy:
                PostQuitMessage(0);
                return 0;
        }
        return DefWindowProc(window, message, wide, @long);
    }

    private static int Scaled(int size) => (int)Math.Round(size * GetDpiForWindow(_window) / 96.0);

    private static void Paint(IntPtr window)
    {
        var screen = BeginPaint(window, out var paint);
        GetClientRect(window, out var all);
        // Drawn aside and copied in one go, else the bar flickers.
        var area = new Rect { Right = Scaled(BarWidth), Bottom = Scaled(Mark + 28 + BarHeight) };
        var left = (all.Right - area.Right) / 2;
        var top = (all.Bottom - area.Bottom) / 2;
        var aside = CreateCompatibleDC(screen);
        var picture = CreateCompatibleBitmap(screen, area.Right, area.Bottom);
        var before = SelectObject(aside, picture);
        Fill(aside, area, Ground);
        var mark = Scaled(Mark);
        if (_icon != IntPtr.Zero) DrawIconEx(aside, (area.Right - mark) / 2, 0, _icon, mark, mark, 0, IntPtr.Zero, 3);
        var bar = area with { Top = area.Bottom - Scaled(BarHeight) };
        Fill(aside, bar, Track);
        if (!_still)
        {
            // A third of the track, easing in at the left and out at the right.
            var part = (Environment.TickCount64 - _since) % BarRound / (double)BarRound;
            part = part * part * (3 - 2 * part);
            var width = area.Right / 3;
            var at = (int)(part * (area.Right + width)) - width;
            Fill(aside, bar with { Left = Math.Max(0, at), Right = Math.Min(area.Right, at + width) }, Accent);
        }
        BitBlt(screen, left, top, area.Right, area.Bottom, aside, 0, 0, SrcCopy);
        ExcludeClipRect(screen, left, top, left + area.Right, top + area.Bottom);
        Fill(screen, all, Ground);
        SelectObject(aside, before);
        DeleteObject(picture);
        DeleteDC(aside);
        EndPaint(window, paint);
    }

    private static void Fill(IntPtr target, Rect area, int colour)
    {
        var brush = CreateSolidBrush(colour);
        FillRect(target, area, brush);
        DeleteObject(brush);
    }

    private static void Cloak(IntPtr window, bool on)
    {
        var value = on ? 1 : 0;
        DwmSetWindowAttribute(window, DwmCloak, value, sizeof(int));
    }

    /// <summary>Windows says how the first window is to show (a shortcut's "Run: Minimized"): left to the main window.</summary>
    private static bool StartsOtherwise()
    {
        GetStartupInfo(out var info);
        return (info.Flags & StartFUseShowWindow) != 0 && info.ShowWindow is not (1 or 5 or 10);
    }

    private const uint WsThickFrame = 0x40000, WsCaption = 0xC00000, WsMinimizeBox = 0x20000, WsMaximizeBox = 0x10000, WsClipChildren = 0x2000000;
    private const uint WmDestroy = 2, WmPaint = 0xF, WmClose = 0x10, WmEraseBackground = 0x14, WmSetIcon = 0x80, WmNcCalcSize = 0x83,
        WmTimer = 0x113, WmEnd = 0x8001;
    private const uint SwpNoSize = 1, SwpNoMove = 2, SwpNoZOrder = 4, SwpNoActivate = 0x10, SwpFrameChanged = 0x20;
    private const uint ImageIcon = 1, LoadFromFile = 0x10, SrcCopy = 0xCC0020, SpiGetClientAreaAnimation = 0x1042, DwmCloak = 13, StartFUseShowWindow = 1;
    private const int CwUseDefault = unchecked((int)0x80000000), SwShowMaximized = 3, SwShow = 5, SmCySizeFrame = 33, SmCxPaddedBorder = 92, IdcAppStarting = 32650;

    private delegate nint WindowProc(IntPtr window, uint message, nint wide, nint @long);

    [StructLayout(LayoutKind.Sequential)]
    private struct WindowClass
    {
        public uint Size, Style;
        public IntPtr Proc;
        public int ClassExtra, WindowExtra;
        public IntPtr Instance, Icon, Cursor, Background, Menu, Name, SmallIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left, Top, Right, Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Message
    {
        public IntPtr Window;
        public uint Kind;
        public nint Wide, Long;
        public uint Time;
        public int X, Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct PaintInfo
    {
        public IntPtr Target;
        public int Erase;
        public Rect Area;
        public int Restore, Update;
        public fixed byte Reserved[32];
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StartupInfo
    {
        public uint Size;
        public IntPtr Reserved, Desktop, Title;
        public uint X, Y, Width, Height, Columns, Rows, Fill, Flags;
        public ushort ShowWindow, ReservedSize;
        public IntPtr Reserved2, Input, Output, Error;
    }

    [DllImport("user32.dll", EntryPoint = "RegisterClassExW", ExactSpelling = true)]
    private static extern ushort RegisterClassEx(in WindowClass kind);
    [DllImport("user32.dll", EntryPoint = "CreateWindowExW", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern IntPtr CreateWindowEx(uint extended, string kind, string title, uint style, int x, int y, int width, int height,
        IntPtr parent, IntPtr menu, IntPtr instance, IntPtr data);
    [DllImport("user32.dll", EntryPoint = "DefWindowProcW", ExactSpelling = true)]
    private static extern nint DefWindowProc(IntPtr window, uint message, nint wide, nint @long);
    [DllImport("user32.dll", EntryPoint = "GetMessageW", ExactSpelling = true)]
    private static extern int GetMessage(out Message message, IntPtr window, uint first, uint last);
    [DllImport("user32.dll", EntryPoint = "DispatchMessageW", ExactSpelling = true)]
    private static extern nint DispatchMessage(in Message message);
    [DllImport("user32.dll", EntryPoint = "PostMessageW", ExactSpelling = true)]
    private static extern int PostMessage(IntPtr window, uint message, nint wide, nint @long);
    [DllImport("user32.dll", EntryPoint = "SendMessageW", ExactSpelling = true)]
    private static extern nint SendMessage(IntPtr window, uint message, nint wide, nint @long);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern void PostQuitMessage(int code);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int DestroyWindow(IntPtr window);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int ShowWindow(IntPtr window, int how);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int UpdateWindow(IntPtr window);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int IsZoomed(IntPtr window);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int GetWindowRect(IntPtr window, out Rect area);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int GetClientRect(IntPtr window, out Rect area);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int InvalidateRect(IntPtr window, IntPtr area, int erase);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint SetTimer(IntPtr window, nint id, uint milliseconds, IntPtr callback);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern IntPtr BeginPaint(IntPtr window, out PaintInfo paint);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int EndPaint(IntPtr window, in PaintInfo paint);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int FillRect(IntPtr target, in Rect area, IntPtr brush);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int DrawIconEx(IntPtr target, int x, int y, IntPtr icon, int width, int height, uint step, IntPtr brush, uint flags);
    [DllImport("user32.dll", EntryPoint = "LoadImageW", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern IntPtr LoadImage(IntPtr module, string name, uint kind, int width, int height, uint flags);
    [DllImport("user32.dll", EntryPoint = "LoadCursorW", ExactSpelling = true)]
    private static extern IntPtr LoadCursor(IntPtr module, nint name);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW", ExactSpelling = true)]
    private static extern int SystemParametersInfo(uint action, uint wide, out int value, uint flags);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern IntPtr MonitorFromRect(in Rect area, uint otherwise);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern uint GetDpiForSystem();
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern IntPtr CreateCompatibleDC(IntPtr target);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern IntPtr CreateCompatibleBitmap(IntPtr target, int width, int height);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern IntPtr SelectObject(IntPtr target, IntPtr thing);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern int DeleteObject(IntPtr thing);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern int DeleteDC(IntPtr target);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern IntPtr CreateSolidBrush(int colour);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern int BitBlt(IntPtr target, int x, int y, int width, int height, IntPtr source, int fromX, int fromY, uint how);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern int ExcludeClipRect(IntPtr target, int left, int top, int right, int bottom);
    [DllImport("dwmapi.dll", ExactSpelling = true)]
    private static extern int DwmSetWindowAttribute(IntPtr window, uint attribute, in int value, int size);
    [DllImport("kernel32.dll", EntryPoint = "GetModuleHandleW", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern IntPtr GetModuleHandle(string? name);
    [DllImport("kernel32.dll", EntryPoint = "GetStartupInfoW", ExactSpelling = true)]
    private static extern void GetStartupInfo(out StartupInfo info);
}
