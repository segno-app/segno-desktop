namespace Segno.Core;

/// The queue column's open or closed state as the app keeps it across restarts. With nothing saved yet (first run, a
/// fresh settings folder) the queue shows: it is open by default; after that the remembered state wins.
public static class QueueColumnState
{
    public const string Open = "open";
    public const string Closed = "closed";

    public static bool IsVisible(string? saved) => saved != Closed;

    public static string Save(bool visible) => visible ? Open : Closed;
}
