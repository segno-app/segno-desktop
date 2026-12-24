using System.Runtime.CompilerServices;
using Segno.WinUI.Services;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace Segno.WinUI;

internal static class Program
{
    /// <summary>Only .NET's core library here: another file may take seconds to load the first time (FileWarmup), and the
    /// warm-up must begin before that.</summary>
    [STAThread]
    public static int Main(string[] args)
    {
        StartupTiming.Mark("main");
        FileWarmup.Start();
        if (args.Length > 0 && args[0] == FileWarmup.PrepareArgument)
        {
            FileWarmup.Wait(TimeSpan.FromSeconds(90));
            StartupTiming.Prepared();
            return 0;
        }
        return Run(args);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static int Run(string[] args)
    {
        // Before any window: the taskbar groups by it.
        WindowsShell.SetAppId();
        var command = args.FirstOrDefault(argument => argument.StartsWith("--"));
        using var instance = SingleInstance.Acquire(command);
        if (instance is null) return 0;
        // "Quit Segno" from the jump list with no app running: nothing to quit, so nothing starts.
        if (command == WindowsShell.QuitArgument) return 0;
        StartupTiming.Mark("instance");
        // The mini player's place is not the window's.
        if (command != WindowsShell.MiniPlayerArgument) StartWindow.Show();
        App.StartCommand = command;
        WinRT.ComWrappersSupport.InitializeComWrappers();
        StartupTiming.Mark("winrt");
        Application.Start(start =>
        {
            var queue = DispatcherQueue.GetForCurrentThread();
            SynchronizationContext.SetSynchronizationContext(new Threading.UiSynchronizationContext(queue));
            Threading.Dispatcher.UIThread.Initialize(queue);
            _ = new App();
        });
        return 0;
    }
}
