using System.Text.Json;
using Segno.Core;

namespace Segno.WinUI.Services;

/// <summary>The few choices the app remembers (the Albums sort, ...): one small JSON file in the data directory.</summary>
public static class LocalSettings
{
    private static readonly KeptFile Kept = new(Path.Combine(AppPaths.DataDirectory, "ui.json"));
    private static Dictionary<string, string>? _values;

    public static string? Get(string key) => Load().GetValueOrDefault(key);

    public static void Set(string key, string value)
    {
        var values = Load();
        if (values.TryGetValue(key, out var old) && old == value) return;
        values[key] = value;
        try
        {
            Kept.Write(JsonSerializer.Serialize(values, StoredJson.Default.DictionaryStringString));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            // A choice that is not remembered is not worth a dialog.
            Log.Failed("settings", error);
        }
    }

    private static Dictionary<string, string> Load() =>
        _values ??= Kept.Read(text => JsonSerializer.Deserialize(text, StoredJson.Default.DictionaryStringString)) ?? [];
}
