namespace Segno.Core;

/// <summary>Everything that keeps a development build apart from the installed app (REQ-QLT-05): its folder, its
/// sign-in, its lock and its taskbar identity. Only the release script builds without DEVELOPMENT.</summary>
public static class AppPaths
{
#if DEVELOPMENT
    public const bool Development = true;
    public const string InstallSuffix = "-development";
    public const string Title = "Segno (Development)";
#else
    public const bool Development = false;
    public const string InstallSuffix = "";
    public const string Title = "Segno";
#endif

    public static string DataDirectory { get; } =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Segno" + InstallSuffix);

    /// <summary>For what the core has to keep, such as plays that Segno has not got yet.</summary>
    public static string KeptDirectory { get; } = Path.Combine(DataDirectory, "segno");

    /// <summary>For what can be read again.</summary>
    public static string CacheDirectory { get; } = Path.Combine(DataDirectory, "cache");

    public static string LogDirectory { get; } = Path.Combine(DataDirectory, "logs");

    /// <summary>The name of the token's entry in Windows Credential Manager.</summary>
    public static string CredentialName { get; } = "Segno for Windows" + InstallSuffix;

    /// <summary>A setting for tests, which the installed app does not have.</summary>
    public static string? TestSetting(string name) => Development ? Environment.GetEnvironmentVariable(name) : null;
}
