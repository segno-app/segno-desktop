
using Segno.Core;

namespace Segno.WinUI.Services;

/// <summary>
/// An error nothing caught (on the UI thread or any other) goes into the log before the app ends, so a crash
/// leaves its trail there. Type, message and stack only: an exception never carries the token.
/// </summary>
public static class UnhandledErrors
{
    public static void Start()
    {
        Microsoft.UI.Xaml.Application.Current.UnhandledException += (_, e) => { Note(e.Exception, "ui thread"); e.Handled = true; };
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
        {
            if (e.ExceptionObject is Exception error) Note(error, "process");
        };
    }

    /// <summary>An error that came out of a posted action, a timer or an async method on the UI thread: logged with its
    /// stack, and the app goes on.</summary>
    public static void Posted(Exception error) => Note(error, "ui thread");

    /// <summary>A failure an event handler caught: logged, and the app goes on.</summary>
    public static void Caught(Exception error, string where) =>
        Log.Failed(where, error);

    private static void Note(Exception error, string where) =>
        Log.Note($"unhandled: {where}: {error.ToString().ReplaceLineEndings(" | ")}");
}
