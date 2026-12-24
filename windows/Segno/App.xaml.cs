using Segno.Core;
using Segno.WinUI.Services;
using Microsoft.UI.Xaml;

namespace Segno.WinUI;

public partial class App : Application
{
    private MainWindow? _window;

    /// <summary>The command this start was given (a jump list item while the app was not running); run once connected.</summary>
    public static string? StartCommand { get; set; }

    public App()
    {
        StartupTiming.Mark("app");
        InitializeComponent();
        StartupTiming.Mark("xaml");
        Log.Start();
        UnhandledErrors.Start();
    }

    /// <summary>Another sign-in, or none any more: a fresh window takes the old one's place.</summary>
    /// <param name="message">What the sign-in page says.</param>
    public void Replace((SignedIn Account, string Token)? signedIn, string? message = null)
    {
        var old = _window;
        _window = new MainWindow(signedIn, message);
        _window.Activate();
        old?.Retire();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        FirstFrame.Watch();
        _window = new MainWindow();
        StartupTiming.Mark("window built");
        FirstFrame.Afterwards(WindowsShell.KeepStartShortcut);
        _window.Activate();
        StartupTiming.Mark("activated");
    }
}
