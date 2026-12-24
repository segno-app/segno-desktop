using System.Text.Json;
using Segno.Core;

namespace Segno.WinUI.Services;

/// <summary>The few choices the app remembers (the Albums sort, ...): one small JSON file in the data directory.</summary>
public static class LocalSettings
{
    private static string FilePath => Path.Combine(AppPaths.DataDirectory, "ui.json");
    private static Dictionary<string, string>? _values;

    public static string? Get(string key) => Load().GetValueOrDefault(key);

    public static void Set(string key, string value)
    {
        var values = Load();
        if (values.TryGetValue(key, out var old) && old == value) return;
        values[key] = value;
        try
        {
            Directory.CreateDirectory(AppPaths.DataDirectory);
            AtomicFile.WriteAllText(FilePath, JsonSerializer.Serialize(values, StoredJson.Default.DictionaryStringString));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            // A choice that is not remembered is not worth a dialog.
            Log.Failed("settings", error);
        }
    }

    /// <summary>The next choice would write over a file that could not be read.</summary>
    private static void SetAside()
    {
        try
        {
            File.Copy(FilePath, FilePath + ".bad", overwrite: true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Log.Failed("settings", error);
        }
    }

    private static Dictionary<string, string> Load()
    {
        if (_values is not null) return _values;
        try
        {
            _values = File.Exists(FilePath)
                ? JsonSerializer.Deserialize(File.ReadAllText(FilePath), StoredJson.Default.DictionaryStringString) ?? []
                : [];
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
            Log.Failed("settings", error);
            SetAside();
            _values = [];
        }
        return _values;
    }
}
