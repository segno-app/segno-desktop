using Segno.Core;
using System.Runtime.InteropServices;

namespace Segno.WinUI.Services;

/// <summary>
/// The app in the Windows shell: the taskbar preview's Previous / Play-Pause / Next buttons, the jump list
/// (recently played albums and tasks) and the commands a jump list item or a second start hands to the running app.
/// </summary>
/// <remarks>
/// <para>The app is unpackaged, so the WinRT <c>JumpList</c> (package identity only) is not open to it: the jump list is
/// the shell's <c>ICustomDestinationList</c>, the buttons <c>ITaskbarList3</c>. Both belong to the process's explicit
/// AppUserModelID, which <see cref="SetAppId"/> sets before the window exists.</para>
/// <para>A command is a command-line argument: <c>--play-pause</c>, <c>--mini-player</c>, <c>--album=&lt;id&gt;</c>.
/// A start with one while the app runs hands it over with WM_COPYDATA (<see cref="SingleInstance"/>).</para>
/// </remarks>
internal sealed class WindowsShell : IDisposable
{
    public static readonly string AppId = "Segno.Windows" + Segno.Core.AppPaths.InstallSuffix.Replace("-", ".");
    public const string PlayPauseArgument = "--play-pause";
    public const string MiniPlayerArgument = "--mini-player";
    public const string QuitArgument = "--quit";
    public const string AlbumArgument = "--album=";

    /// <summary>The WM_COPYDATA tag of a handed-over command.</summary>
    public const int CommandCopyData = 0x5365676E; // "Segn"

    private const int PreviousId = 1;
    private const int PlayPauseId = 2;
    private const int NextId = 3;

    private readonly IntPtr _window;
    private readonly SubclassProc _proc;
    private readonly uint _taskbarButtonCreated;
    private readonly IntPtr _previousIcon;
    private readonly IntPtr _playIcon;
    private readonly IntPtr _pauseIcon;
    private readonly IntPtr _nextIcon;
    private ITaskbarList3? _taskbar;
    private bool _buttonsAdded;
    private bool _showsPause;
    private bool _enabled;

    public WindowsShell(IntPtr window)
    {
        _window = window;
        _taskbarButtonCreated = RegisterWindowMessage("TaskbarButtonCreated");
        _previousIcon = GlyphIcons.Create(Glyph.Previous);
        _playIcon = GlyphIcons.Create(Glyph.Play);
        _pauseIcon = GlyphIcons.Create(Glyph.Pause);
        _nextIcon = GlyphIcons.Create(Glyph.Next);
        _proc = WindowProc;
        SetWindowSubclass(window, _proc, 1, IntPtr.Zero);
    }

    /// <summary>Previous, Play/Pause or Next pressed in the taskbar preview.</summary>
    public event Action<TaskbarButton>? ButtonPressed;

    /// <summary>A command from a jump list item or a second start.</summary>
    public event Action<string>? CommandReceived;

    /// <summary>Windows is ending the session (WM_ENDSESSION): the process goes once the handler returns. Not raised for
    /// a shutdown that was cancelled.</summary>
    public event Action? SessionEnding;

    /// <summary>The window's screen has another scaling now (WM_DPICHANGED), or it went to another screen.</summary>
    public event Action? ScaleChanged;

    /// <summary>The computer woke from sleep (WM_POWERBROADCAST).</summary>
    public event Action? Resumed;

    /// <summary>The computer is about to sleep: Windows waits up to two seconds for the handler.</summary>
    public event Action? Suspending;

    /// <summary>
    /// Before any window: the taskbar groups the app's window, its buttons and its jump list under this id. Windows names
    /// an id by the Start menu shortcut that carries it, so the app keeps one ("Segno", this exe) for the media card (SMTC),
    /// which otherwise says "Unknown app"; it also starts the app from the Start menu.
    /// </summary>
    public static void SetAppId() => SetCurrentProcessExplicitAppUserModelID(AppId);

    /// <summary>The Start menu shortcut that names <see cref="AppId"/>: written when it is missing or points elsewhere,
    /// before the media card is made. Reading it takes a while, so it waits for the first frame.</summary>
    public static void KeepStartShortcut()
    {
        try
        {
            EnsureStartShortcut();
        }
        catch (Exception exception)
        {
            // Nothing from the shell may end the app.
            Log.Note($"start menu shortcut not written: {exception.GetType().Name}");
        }
    }

    private static void EnsureStartShortcut()
    {
        if (Environment.ProcessPath is not { } exe) return;
        var path = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), AppPaths.Title + ".lnk");
        if (File.Exists(path))
        {
            var existing = (IShellLinkW)new ShellLink();
            ((IPersistFile)existing).Load(path, 0);
            var target = new char[1024];
            existing.GetPath(target, target.Length, IntPtr.Zero, 0);
            if (string.Equals(new string(target).TrimEnd('\0'), exe, StringComparison.OrdinalIgnoreCase)
                && ReadString((IPropertyStore)existing, AppIdKey) == AppId) return;
        }
        var link = (IShellLinkW)new ShellLink();
        link.SetPath(exe);
        link.SetIconLocation(exe, 0);
        link.SetDescription("Plays the music of your Segno server");
        SetString((IPropertyStore)link, AppIdKey, AppId);
        ((IPersistFile)link).Save(path, true);
    }

    private static string? ReadString(IPropertyStore store, PropertyKey key)
    {
        store.GetValue(ref key, out var value);
        try
        {
            return value.Type == VtLpwstr ? Marshal.PtrToStringUni(value.Pointer) : null;
        }
        finally
        {
            PropVariantClear(ref value);
        }
    }

    [DllImport("ole32.dll")]
    private static extern int PropVariantClear(ref PropVariant value);

    private static void SetString(IPropertyStore store, PropertyKey key, string text)
    {
        var value = new PropVariant { Type = VtLpwstr, Pointer = Marshal.StringToCoTaskMemUni(text) };
        try
        {
            store.SetValue(ref key, ref value);
            store.Commit();
        }
        finally
        {
            Marshal.FreeCoTaskMem(value.Pointer);
        }
    }

    /// <summary>The play button shows Pause while music plays; all three are off while nothing is queued.</summary>
    public void ShowState(bool showsPause, bool enabled)
    {
        _showsPause = showsPause;
        _enabled = enabled;
        if (_buttonsAdded) UpdateButtons(add: false);
    }

    private IntPtr WindowProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam, IntPtr id, IntPtr data)
    {
        if (message == _taskbarButtonCreated)
        {
            // Explorer started (again): the buttons go on the new taskbar button.
            _buttonsAdded = false;
            UpdateButtons(add: true);
        }
        else if (message == WmCommand && ((long)wParam >> 16 & 0xFFFF) == ThbnClicked)
        {
            switch ((int)((long)wParam & 0xFFFF))
            {
                case PreviousId: ButtonPressed?.Invoke(TaskbarButton.Previous); break;
                case PlayPauseId: ButtonPressed?.Invoke(TaskbarButton.PlayPause); break;
                case NextId: ButtonPressed?.Invoke(TaskbarButton.Next); break;
            }
            return IntPtr.Zero;
        }
        else if (message == WmEndSession && wParam != IntPtr.Zero)
        {
            SessionEnding?.Invoke();
        }
        else if (message == WmDpiChanged)
        {
            // Before WinUI gives the window its new size.
            ScaleChanged?.Invoke();
        }
        else if (message == WmPowerBroadcast && (wParam == PbtApmResumeSuspend || wParam == PbtApmResumeAutomatic))
        {
            Resumed?.Invoke();
        }
        else if (message == WmPowerBroadcast && wParam == PbtApmSuspend)
        {
            Suspending?.Invoke();
        }
        else if (message == WmCopyData)
        {
            var copy = Marshal.PtrToStructure<CopyDataStruct>(lParam);
            // Any program of this user can send one: a command is short text, whole characters.
            if ((int)copy.Data == CommandCopyData && copy.Pointer != IntPtr.Zero && copy.Size is >= 2 and <= 4096
                && copy.Size % 2 == 0)
            {
                CommandReceived?.Invoke(Marshal.PtrToStringUni(copy.Pointer, (int)copy.Size / 2));
                return 1;
            }
        }
        return DefSubclassProc(window, message, wParam, lParam);
    }

    private void UpdateButtons(bool add)
    {
        try
        {
            if (_taskbar is null)
            {
                _taskbar = (ITaskbarList3)new TaskbarList();
                _taskbar.HrInit();
            }
            var flags = _enabled ? ThbfEnabled : ThbfDisabled;
            var buttons = new[]
            {
                Button(PreviousId, _previousIcon, "Previous", flags),
                Button(PlayPauseId, _showsPause ? _pauseIcon : _playIcon, _showsPause ? "Pause" : "Play", flags),
                Button(NextId, _nextIcon, "Next", flags),
            };
            var result = add || !_buttonsAdded
                ? _taskbar.ThumbBarAddButtons(_window, (uint)buttons.Length, buttons)
                : _taskbar.ThumbBarUpdateButtons(_window, (uint)buttons.Length, buttons);
            if (result >= 0 && !_buttonsAdded) Log.Note("taskbar buttons added");
            if (result >= 0) _buttonsAdded = true;
            else Log.Note($"taskbar buttons not shown: 0x{result:X8}");
        }
        catch (COMException)
        {
            // No taskbar (Explorer not running): nothing to show the buttons on.
        }
    }

    private static ThumbButton Button(int id, IntPtr icon, string tip, uint flags) => new()
    {
        Mask = ThbIcon | ThbTooltip | ThbFlags,
        Id = (uint)id,
        Icon = icon,
        Tip = tip,
        Flags = flags,
    };

    /// <summary>
    /// The jump list: "Recently played" with up to <paramref name="albums"/>' first four (an item plays that album) and
    /// the tasks Play / Pause, Mini player and Quit Segno. Items the user removed from the list stay out of it.
    /// </summary>
    public static void UpdateJumpList(IReadOnlyList<(string Id, string Name)> albums)
    {
        try
        {
            var list = (ICustomDestinationList)new DestinationList();
            list.SetAppID(AppId);
            var arrayId = typeof(IObjectArray).GUID;
            list.BeginList(out _, ref arrayId, out var removedObject);
            var removed = Arguments((IObjectArray)removedObject);
            var exe = Environment.ProcessPath ?? "";

            var recent = (IObjectCollection)new EnumerableObjectCollection();
            foreach (var (id, name) in albums.Where(album => !removed.Contains(AlbumArgument + album.Id)).Take(4))
                recent.AddObject(Link(exe, AlbumArgument + id, name, $"Play {name}"));
            if (((IObjectArray)recent).GetCount() > 0) list.AppendCategory("Recently played", (IObjectArray)recent);

            var tasks = (IObjectCollection)new EnumerableObjectCollection();
            tasks.AddObject(Link(exe, PlayPauseArgument, "Play / Pause", "Play or pause where the music plays"));
            tasks.AddObject(Link(exe, MiniPlayerArgument, "Mini player", "Segno as a small window on top"));
            tasks.AddObject(Link(exe, QuitArgument, "Quit Segno", "Stop the music and close Segno"));
            list.AddUserTasks((IObjectArray)tasks);
            list.CommitList();
        }
        catch (COMException exception)
        {
            Log.Note($"jump list not updated: 0x{exception.HResult:X8}");
        }
    }

    /// <summary>Removes the jump list, at sign-out: its albums are that account's.</summary>
    public static void ClearJumpList()
    {
        try
        {
            ((ICustomDestinationList)new DestinationList()).DeleteList(AppId);
        }
        catch (Exception exception)
        {
            // Also when there was none to delete.
            Log.Note($"jump list not cleared: 0x{exception.HResult:X8}");
        }
    }

    private static HashSet<string> Arguments(IObjectArray items)
    {
        var arguments = new HashSet<string>();
        var linkId = typeof(IShellLinkW).GUID;
        for (uint i = 0; i < items.GetCount(); i++)
        {
            items.GetAt(i, ref linkId, out var item);
            var text = new char[1024];
            ((IShellLinkW)item).GetArguments(text, text.Length);
            arguments.Add(new string(text).TrimEnd('\0'));
        }
        return arguments;
    }

    private static IShellLinkW Link(string exe, string arguments, string title, string description)
    {
        var link = (IShellLinkW)new ShellLink();
        link.SetPath(exe);
        link.SetArguments(arguments);
        link.SetDescription(description);
        link.SetIconLocation(exe, 0);
        SetString((IPropertyStore)link, TitleKey, title);
        return link;
    }

    /// <summary>Hands a command to the running app's window; false when it did not take it.</summary>
    public static bool Send(IntPtr window, string command)
    {
        var text = Marshal.StringToHGlobalUni(command);
        try
        {
            var copy = new CopyDataStruct { Data = CommandCopyData, Size = (uint)(command.Length * 2), Pointer = text };
            var block = Marshal.AllocHGlobal(Marshal.SizeOf<CopyDataStruct>());
            try
            {
                Marshal.StructureToPtr(copy, block, false);
                // A hung app must not hang this start: 5 s at most.
                return SendMessageTimeout(window, WmCopyData, IntPtr.Zero, block, SmtoAbortIfHung, 5000, out var result) != IntPtr.Zero
                    && result != IntPtr.Zero;
            }
            finally
            {
                Marshal.FreeHGlobal(block);
            }
        }
        finally
        {
            Marshal.FreeHGlobal(text);
        }
    }

    public void Dispose()
    {
        RemoveWindowSubclass(_window, _proc, 1);
        foreach (var icon in new[] { _previousIcon, _playIcon, _pauseIcon, _nextIcon })
            if (icon != IntPtr.Zero) DestroyIcon(icon);
    }

    // ---- Win32 and shell COM ----

    private const uint WmCommand = 0x0111;
    private const uint WmCopyData = 0x004A;
    private const uint WmEndSession = 0x0016;
    private const uint WmPowerBroadcast = 0x0218;
    private const uint WmDpiChanged = 0x02E0;
    private const int PbtApmSuspend = 4;
    private const nint PbtApmResumeSuspend = 0x0007;
    private const nint PbtApmResumeAutomatic = 0x0012;
    private const int ThbnClicked = 0x1800;
    private const uint ThbIcon = 0x2;
    private const uint ThbTooltip = 0x4;
    private const uint ThbFlags = 0x8;
    private const uint ThbfEnabled = 0x0;
    private const uint ThbfDisabled = 0x1;
    private const ushort VtLpwstr = 31;

    private static readonly PropertyKey AppIdKey = new() { FormatId = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), PropertyId = 5 };
    private static readonly PropertyKey TitleKey = new() { FormatId = new Guid("F29F85E0-4FF9-1068-AB91-08002B27B3D9"), PropertyId = 2 };

    private delegate IntPtr SubclassProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam, IntPtr id, IntPtr data);

    // comctl32 is not a KnownDLL: without this, a copy beside Segno.exe would be loaded first.
    [DllImport("comctl32.dll")]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern bool SetWindowSubclass(IntPtr window, SubclassProc proc, nuint id, IntPtr data);

    [DllImport("comctl32.dll")]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern bool RemoveWindowSubclass(IntPtr window, SubclassProc proc, nuint id);

    [DllImport("comctl32.dll")]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern IntPtr DefSubclassProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern uint RegisterWindowMessage(string name);

    private const uint SmtoAbortIfHung = 0x2;

    [DllImport("user32.dll")]
    private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wParam, IntPtr lParam, uint flags,
        uint timeout, out IntPtr result);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(IntPtr icon);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SetCurrentProcessExplicitAppUserModelID(string id);

    [StructLayout(LayoutKind.Sequential)]
    private struct CopyDataStruct
    {
        public nint Data;
        public uint Size;
        public IntPtr Pointer;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct ThumbButton
    {
        public uint Mask;
        public uint Id;
        public uint Bitmap;
        public IntPtr Icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Tip;
        public uint Flags;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PropertyKey
    {
        public Guid FormatId;
        public uint PropertyId;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PropVariant
    {
        public ushort Type;
        public ushort Reserved1;
        public ushort Reserved2;
        public ushort Reserved3;
        public IntPtr Pointer;
        public IntPtr Pointer2;
    }

    [ComImport, Guid("56FDF344-FD6D-11d0-958A-006097C9A090"), ClassInterface(ClassInterfaceType.None)]
    private class TaskbarList;

    [ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface ITaskbarList3
    {
        void HrInit();
        void AddTab(IntPtr window);
        void DeleteTab(IntPtr window);
        void ActivateTab(IntPtr window);
        void SetActiveAlt(IntPtr window);
        void MarkFullscreenWindow(IntPtr window, [MarshalAs(UnmanagedType.Bool)] bool fullscreen);
        void SetProgressValue(IntPtr window, ulong completed, ulong total);
        void SetProgressState(IntPtr window, int flags);
        void RegisterTab(IntPtr tab, IntPtr window);
        void UnregisterTab(IntPtr tab);
        void SetTabOrder(IntPtr tab, IntPtr insertBefore);
        void SetTabActive(IntPtr tab, IntPtr window, uint reserved);
        [PreserveSig] int ThumbBarAddButtons(IntPtr window, uint count, [MarshalAs(UnmanagedType.LPArray)] ThumbButton[] buttons);
        [PreserveSig] int ThumbBarUpdateButtons(IntPtr window, uint count, [MarshalAs(UnmanagedType.LPArray)] ThumbButton[] buttons);
    }

    [ComImport, Guid("77f10cf0-3db5-4966-b520-b7c54fd35ed6"), ClassInterface(ClassInterfaceType.None)]
    private class DestinationList;

    [ComImport, Guid("6332debf-87b5-4670-90c0-5e57b408a49e"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface ICustomDestinationList
    {
        void SetAppID([MarshalAs(UnmanagedType.LPWStr)] string id);
        void BeginList(out uint minSlots, ref Guid riid, [MarshalAs(UnmanagedType.Interface)] out object removed);
        void AppendCategory([MarshalAs(UnmanagedType.LPWStr)] string category, IObjectArray items);
        void AppendKnownCategory(int category);
        void AddUserTasks(IObjectArray tasks);
        void CommitList();
        void GetRemovedDestinations(ref Guid riid, [MarshalAs(UnmanagedType.Interface)] out object removed);
        void DeleteList([MarshalAs(UnmanagedType.LPWStr)] string id);
    }

    [ComImport, Guid("2d3468c1-36a7-43b6-ac24-d3f02fd9607a"), ClassInterface(ClassInterfaceType.None)]
    private class EnumerableObjectCollection;

    [ComImport, Guid("92ca9dcd-5622-4bba-a805-5e9f541bd8c9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IObjectArray
    {
        uint GetCount();
        void GetAt(uint index, ref Guid riid, [MarshalAs(UnmanagedType.Interface)] out object item);
    }

    [ComImport, Guid("5632b1a4-e38a-400a-928a-d4cd63230295"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IObjectCollection
    {
        uint GetCount();
        void GetAt(uint index, ref Guid riid, [MarshalAs(UnmanagedType.Interface)] out object item);
        void AddObject([MarshalAs(UnmanagedType.Interface)] object item);
    }

    [ComImport, Guid("00021401-0000-0000-C000-000000000046"), ClassInterface(ClassInterfaceType.None)]
    private class ShellLink;

    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPArray)] char[] file, int size, IntPtr findData, uint flags);
        void GetIDList(out IntPtr list);
        void SetIDList(IntPtr list);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPArray)] char[] name, int size);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPArray)] char[] directory, int size);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string directory);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPArray)] char[] arguments, int size);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string arguments);
        void GetHotkey(out ushort hotkey);
        void SetHotkey(ushort hotkey);
        void GetShowCmd(out int command);
        void SetShowCmd(int command);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPArray)] char[] path, int size, out int index);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved);
        void Resolve(IntPtr window, uint flags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
    }

    [ComImport, Guid("0000010b-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPersistFile
    {
        void GetClassID(out Guid id);
        [PreserveSig] int IsDirty();
        void Load([MarshalAs(UnmanagedType.LPWStr)] string path, uint mode);
        void Save([MarshalAs(UnmanagedType.LPWStr)] string path, [MarshalAs(UnmanagedType.Bool)] bool remember);
    }

    [ComImport, Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPropertyStore
    {
        uint GetCount();
        void GetAt(uint index, out PropertyKey key);
        void GetValue(ref PropertyKey key, out PropVariant value);
        void SetValue(ref PropertyKey key, ref PropVariant value);
        void Commit();
    }
}

public enum TaskbarButton { Previous, PlayPause, Next }

/// <summary>White glyphs of Segoe Fluent Icons as 16-pixel (at the window's scale) icons for the taskbar buttons.</summary>
internal static class GlyphIcons
{
    public static IntPtr Create(string glyph)
    {
        var size = Math.Max(16, (int)Math.Round(16 * GetDpiForSystem() / 96.0));
        var screen = GetDC(IntPtr.Zero);
        var memory = CreateCompatibleDC(screen);
        var info = new BitmapInfo
        {
            Size = (uint)Marshal.SizeOf<BitmapInfo>(),
            Width = size,
            Height = -size,
            Planes = 1,
            BitCount = 32,
        };
        var bitmap = CreateDIBSection(memory, ref info, 0, out var bits, IntPtr.Zero, 0);
        if (bitmap == IntPtr.Zero || bits == IntPtr.Zero)
        {
            DeleteDC(memory);
            ReleaseDC(IntPtr.Zero, screen);
            return IntPtr.Zero;
        }
        var oldBitmap = SelectObject(memory, bitmap);
        var font = CreateFont(-(int)(size * 0.9), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, AntialiasedQuality, 0, "Segoe Fluent Icons");
        var oldFont = SelectObject(memory, font);
        SetBkMode(memory, 1);
        SetTextColor(memory, 0xFFFFFF);
        var rect = new Rect { Right = size, Bottom = size };
        DrawText(memory, glyph, -1, ref rect, DtCenter | DtVCenter | DtSingleLine | DtNoClip);
        GdiFlush();

        // GDI draws white on black without alpha: the brightness becomes the alpha of white, premultiplied.
        var pixels = new int[size * size];
        Marshal.Copy(bits, pixels, 0, pixels.Length);
        for (var i = 0; i < pixels.Length; i++)
        {
            var level = pixels[i] & 0xFF;
            pixels[i] = level << 24 | level << 16 | level << 8 | level;
        }
        Marshal.Copy(pixels, 0, bits, pixels.Length);

        SelectObject(memory, oldFont);
        SelectObject(memory, oldBitmap);
        DeleteObject(font);
        var mask = CreateBitmap(size, size, 1, 1, IntPtr.Zero);
        var iconInfo = new IconInfo { IsIcon = true, Mask = mask, Color = bitmap };
        var icon = CreateIconIndirect(ref iconInfo);
        DeleteObject(mask);
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(IntPtr.Zero, screen);
        return icon;
    }

    private const uint AntialiasedQuality = 4;
    private const uint DtCenter = 0x1;
    private const uint DtVCenter = 0x4;
    private const uint DtSingleLine = 0x20;
    private const uint DtNoClip = 0x100;

    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapInfo
    {
        public uint Size;
        public int Width;
        public int Height;
        public ushort Planes;
        public ushort BitCount;
        public uint Compression;
        public uint SizeImage;
        public int XPelsPerMeter;
        public int YPelsPerMeter;
        public uint ClrUsed;
        public uint ClrImportant;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct IconInfo
    {
        [MarshalAs(UnmanagedType.Bool)] public bool IsIcon;
        public int HotspotX;
        public int HotspotY;
        public IntPtr Mask;
        public IntPtr Color;
    }

    [DllImport("user32.dll")] private static extern uint GetDpiForSystem();
    [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr window, IntPtr dc);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int DrawText(IntPtr dc, string text, int count, ref Rect rect, uint format);
    [DllImport("user32.dll")] private static extern IntPtr CreateIconIndirect(ref IconInfo info);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateDIBSection(IntPtr dc, ref BitmapInfo info, uint usage, out IntPtr bits, IntPtr section, uint offset);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateBitmap(int width, int height, uint planes, uint bitCount, IntPtr bits);
    [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr item);
    [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr item);
    [DllImport("gdi32.dll")] private static extern int SetBkMode(IntPtr dc, int mode);
    [DllImport("gdi32.dll")] private static extern uint SetTextColor(IntPtr dc, uint color);
    [DllImport("gdi32.dll")] private static extern bool GdiFlush();
    [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr CreateFont(int height, int width, int escapement, int orientation, int weight, uint italic,
        uint underline, uint strikeOut, uint charSet, uint outPrecision, uint clipPrecision, uint quality, uint pitchAndFamily, string face);
}
