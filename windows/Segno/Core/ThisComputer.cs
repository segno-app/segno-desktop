using System.Runtime.InteropServices;
using Segno.Client;

namespace Segno.Core;

/// <summary>This computer as Segno sees it (contract §7.9.17).</summary>
public static class ThisComputer
{
    private const byte NoSystemBattery = 128, Unknown = 255;

    public static string Version { get; } = typeof(ThisComputer).Assembly.GetName().Version?.ToString(3) ?? "0.0.0";

    public static ThisDevice Device { get; } = new(
        InstallId(new KeptFile(Path.Combine(AppPaths.DataDirectory, "install-id"))), Environment.MachineName, "windows", null, "segno-windows",
        "Segno for Windows", Version, HasBattery());

    public static Kind Kind => Device.Laptop ? Kind.Laptop : Kind.Desktop;

    /// <summary>Made once per installation and kept across updates.</summary>
    internal static string InstallId(KeptFile file)
    {
        var stored = file.Read(text => Guid.TryParse(text.Trim(), out var id) ? id.ToString() : "");
        if (stored is { Length: > 0 }) return stored;
        var made = Guid.NewGuid().ToString();
        // The old one is most likely good, and there again at the next start.
        if (file.Unread) return made;
        try
        {
            file.Write(made);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            // For this run only.
            Log.Failed("keeping the install id", error);
        }
        return made;
    }

    private static bool HasBattery() =>
        GetSystemPowerStatus(out var status) && status.BatteryFlag is not (NoSystemBattery or Unknown);

    [StructLayout(LayoutKind.Sequential)]
    private struct SystemPowerStatus
    {
        public byte AcLineStatus;
        public byte BatteryFlag;
        public byte BatteryLifePercent;
        public byte SystemStatusFlag;
        public int BatteryLifeTime;
        public int BatteryFullLifeTime;
    }

    [DllImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetSystemPowerStatus(out SystemPowerStatus status);
}
