using System.Globalization;

namespace Segno.WinUI.Services;

/// <summary>The app's words for lengths and times: one short form, rounded once.</summary>
public static class Formatting
{
    private static readonly string[] Months = CultureInfo.InvariantCulture.DateTimeFormat.MonthNames;

    /// <summary>Facts in one line, "1998 · 12 songs · 30m"; those not known are left out.</summary>
    public static string Facts(params string?[] facts) => string.Join(" · ", facts.Where(fact => !string.IsNullOrWhiteSpace(fact)));

    /// <summary>A year Segno knows, else null.</summary>
    public static string? Year(int? year) => year is > 0 ? year.ToString() : null;

    /// <summary>The release type as a word, "EP", "Live", "Compilation"…: the first that is not a plain album (Segno lists
    /// "album" with "live"); null for a plain album.</summary>
    public static string? SpecialReleaseKind(IReadOnlyList<string> types) => KindWord(SpecialKind(types));

    private static string? SpecialKind(IReadOnlyList<string> types) =>
        types.FirstOrDefault(type => !string.Equals(type, "album", StringComparison.OrdinalIgnoreCase));

    private static string? KindWord(string? kind)
    {
        if (string.IsNullOrWhiteSpace(kind)) return null;
        return kind.ToLowerInvariant() switch
        {
            "ep" => "EP",
            var other => char.ToUpperInvariant(other[0]) + other[1..],
        };
    }

    /// <summary>A song, to the nearest second: "4:10" ("1:02:03" over an hour).</summary>
    public static string SongLength(long? milliseconds) => milliseconds is { } ms ? Clock((ms + 500) / 1000) : "";

    /// <summary>A place in a song: its part of a second is dropped.</summary>
    public static string SongPlace(long milliseconds) => Clock(milliseconds / 1000);

    /// <summary>"2:14 of 5:43".</summary>
    public static string PlaceOfLength(long place, long length) => $"{SongPlace(place)} of {SongLength(length)}";

    private static string Clock(long seconds)
    {
        var h = seconds / 3600;
        var m = seconds / 60 % 60;
        var s = seconds % 60;
        return h > 0 ? $"{h}:{m:00}:{s:00}" : $"{m}:{s:00}";
    }

    /// <summary>Every other length: "38m", "1h 11m", at least "1m"; empty without a length.</summary>
    public static string Collection(long? milliseconds)
    {
        if (milliseconds is not { } ms || ms <= 0) return "";
        var minutes = Math.Max(1, (int)Math.Round(ms / 60000.0, MidpointRounding.AwayFromZero));
        return minutes >= 60 ? $"{minutes / 60}h {minutes % 60}m" : $"{minutes}m";
    }

    public static string SongLength(ulong milliseconds) => SongLength((long)milliseconds);

    public static string Collection(ulong milliseconds) => Collection((long)milliseconds);

    public static string Count(long count, string one, string many) =>
        count == 1 ? $"1 {one}" : $"{count.ToString("N0", CultureInfo.InvariantCulture)} {many}";

    /// <summary>"today", "yesterday", "3 days ago", "a week ago", "2 weeks ago", then "in March" (with the year when another).</summary>
    public static string Relative(DateTimeOffset date, DateTimeOffset now)
    {
        var days = (now.ToLocalTime().Date - Min(date, now).ToLocalTime().Date).Days;
        switch (days)
        {
            case < 1: return "today";
            case 1: return "yesterday";
            case < 7: return $"{days} days ago";
            case < 14: return "a week ago";
            case < 30: return $"{days / 7} weeks ago";
        }
        var local = date.ToLocalTime();
        var month = Months[local.Month - 1];
        return local.Year == now.ToLocalTime().Year ? $"in {month}" : $"in {month} {local.Year}";
    }

    /// <summary>"now", "5 minutes ago", "2 hours ago", "yesterday", then the relative date.</summary>
    public static string Ago(DateTimeOffset date, DateTimeOffset now)
    {
        // Just after midnight ten minutes ago was yesterday.
        if (date.LocalDateTime.Date != now.LocalDateTime.Date) return Relative(date, now);
        var age = now - date;
        if (age < TimeSpan.FromMinutes(1)) return "now";
        if (age < TimeSpan.FromHours(1)) return age.Minutes == 1 ? "a minute ago" : $"{(int)age.TotalMinutes} minutes ago";
        return (int)age.TotalHours == 1 ? "an hour ago" : $"{(int)age.TotalHours} hours ago";
    }

    /// <summary>"Nov 2026".</summary>
    public static string MonthYear(DateTimeOffset date) =>
        $"{Months[date.ToLocalTime().Month - 1][..3]} {date.ToLocalTime().Year}";

    private static DateTimeOffset Min(DateTimeOffset a, DateTimeOffset b) => a < b ? a : b;
}
