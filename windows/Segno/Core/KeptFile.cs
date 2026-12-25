namespace Segno.Core;

/// <summary>A small file of the app. Another program, such as a virus scanner, can hold it for a moment: then each step
/// is tried again, for a third of a second at most, because the caller waits. Contents that could not be read are set
/// aside before the next ones are written, never written over.</summary>
public sealed class KeptFile(string path)
{
    // ERROR_ACCESS_DENIED (what a rename over an open file says), ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
    private const int AccessDenied = 5, SharingViolation = 32, LockViolation = 33;
    private static readonly int[] Waits = [5, 10, 20, 40, 80, 160];

    /// <summary>There is a file with contents that <see cref="Read"/> did not give.</summary>
    public bool Unread { get; private set; }

    /// <summary>Null without a file, and when it cannot be read or <paramref name="parse"/> does not understand it.</summary>
    public T? Read<T>(Func<string, T?> parse) where T : class
    {
        try
        {
            return Patiently(() => File.Exists(path) ? File.ReadAllText(path) : null) is { } text ? parse(text) : null;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or FormatException or System.Text.Json.JsonException)
        {
            Log.Failed($"reading {Path.GetFileName(path)}", error);
            Unread = true;
            return null;
        }
    }

    /// <summary>Through a temporary file and a rename, so a crash never leaves half a file.</summary>
    /// <exception cref="IOException" />
    /// <exception cref="UnauthorizedAccessException" />
    public void Write(string contents)
    {
        if (Path.GetDirectoryName(path) is { } folder) Directory.CreateDirectory(folder);
        if (Unread) Patiently(SetAside);
        Unread = false;
        var temporary = path + ".tmp";
        using (var file = Patiently(() => File.Create(temporary)))
        {
            file.Write(System.Text.Encoding.UTF8.GetBytes(contents));
            // Else the rename may reach the disk before the contents do.
            file.Flush(flushToDisk: true);
        }
        Patiently(() => File.Move(temporary, path, overwrite: true));
    }

    /// <summary>Under a name that is free: what was set aside before may still be needed.</summary>
    private void SetAside()
    {
        if (!File.Exists(path)) return;
        var free = path + ".bad";
        for (var number = 2; File.Exists(free); number++) free = $"{path}.bad-{number}";
        File.Move(path, free);
    }

    private static void Patiently(Action step) => Patiently(() =>
    {
        step();
        return true;
    });

    private static T Patiently<T>(Func<T> step)
    {
        foreach (var wait in Waits)
        {
            try
            {
                return step();
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException
                && (error.HResult & 0xFFFF) is (AccessDenied or SharingViolation or LockViolation))
            {
                Thread.Sleep(wait);
            }
        }
        return step();
    }
}
