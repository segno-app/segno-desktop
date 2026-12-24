using System.Globalization;
using System.Reflection;

namespace Segno.WinUI.Services;

/// <summary>This build's version, commit and date (Settings, About): from the assembly's informational version
/// ("0.1.0+&lt;commit&gt;", which the SDK stamps from git) and the file's write time.</summary>
public static class BuildInfo
{
    private static readonly Assembly App = typeof(BuildInfo).Assembly;

    private static string Informational =>
        App.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "0.0.0";

    public static string Version => Informational.Split('+')[0];

    public static string Commit => Informational.Split('+') is [_, var commit, ..] ? commit : "unknown";

    public static string Copyright => App.GetCustomAttribute<AssemblyCopyrightAttribute>()?.Copyright ?? "";

    public static string Configuration =>
#if DEBUG
        "Debug";
#else
        "Release";
#endif

    public static string Built => App.Location is { Length: > 0 } path && File.Exists(path)
        ? File.GetLastWriteTime(path).ToString("d MMMM yyyy, HH:mm", CultureInfo.CurrentCulture)
        : "unknown";
}
