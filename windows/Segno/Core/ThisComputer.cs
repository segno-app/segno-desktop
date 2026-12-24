using System.Runtime.InteropServices;
using Segno.Client;

namespace Segno.Core;

/// <summary>This computer as Segno sees it (contract §7.9.17).</summary>
public static class ThisComputer
{
    private const byte NoSystemBattery = 128, Unknown = 255;

    public static string Version { get; } = typeof(ThisComputer).Assembly.GetName().Version?.ToString(3) ?? "0.0.0";

    public static ThisDevice Device { get; } = new(InstallId(), Environment.MachineName, "windows", null, "segno-windows",
        "Segno for Windows", Version, HasBattery());

    public static Kind Kind => Device.Laptop ? Kind.Laptop : Kind.Desktop;

    /// <summary>Made once per installation and kept across updates.</summary>
    private static string InstallId()
    {
        var path = Path.Combine(AppPaths.DataDirectory, "install-id");
        if (File.Exists(path) && Guid.TryParse(File.ReadAllText(path).Trim(), out var stored)) return stored.ToString();
        Directory.CreateDirectory(AppPaths.DataDirectory);
        var made = Guid.NewGuid().ToString();
        AtomicFile.WriteAllText(path, made);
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
