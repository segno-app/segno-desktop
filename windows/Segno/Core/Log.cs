using Segno.Client;

namespace Segno.Core;

/// <summary>What the app itself has to say, in the one log with the core (`logs\segno.log`). Never a token or a
/// password.</summary>
public static class Log
{
    public static void Start() => SegnoClientFfiMethods.StartLog(AppPaths.LogDirectory);

    public static void Note(string line) => SegnoClientFfiMethods.WriteLog(line);

    /// <summary>A failure that the app went on after. An exception never carries the token.</summary>
    public static void Failed(string what, Exception error) => Note($"failed: {what}: {error.GetType().Name}: {error.Message}");
}
