namespace Segno.Core;

/// <summary>Writes a file through a temporary file and a rename, so a crash never leaves half a file.</summary>
public static class AtomicFile
{
    public static void WriteAllText(string path, string contents)
    {
        var temporary = path + ".tmp";
        using (var file = File.Create(temporary))
        {
            file.Write(System.Text.Encoding.UTF8.GetBytes(contents));
            // Else the rename may reach the disk before the contents do.
            file.Flush(flushToDisk: true);
        }
        File.Move(temporary, path, overwrite: true);
    }
}
