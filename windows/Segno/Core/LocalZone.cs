using Segno.Client;

namespace Segno.Core;

/// <summary>This computer's time zone, for the core's headings.</summary>
public sealed class LocalZone : Zone
{
    public int Offset(ulong at) =>
        (int)TimeZoneInfo.Local.GetUtcOffset(DateTimeOffset.FromUnixTimeMilliseconds((long)at)).TotalSeconds;
}
