using Segno.Client;

namespace Segno.Core;

/// <summary>From a press of Skip Album or Dislike until the DJ has gone on: a second press meanwhile would skip the next
/// album too (REQ-QUE-07).</summary>
public sealed class SkipWait
{
    /// <summary>Longer than the core waits for an answer (REQ-CON-06): 10 s, and up to 2 s behind an earlier press.</summary>
    public static readonly TimeSpan Longest = TimeSpan.FromSeconds(13);

    private (string Queue, string? Album)? _from;

    public bool IsOn => _from is not null;

    public void Start(Queue queue) => _from = Place(queue);

    /// <summary>Ends when Segno has another queue, or is at another album of it. Songs that somebody adds or removes
    /// meanwhile are no answer.</summary>
    public void Follow(Queue? queue)
    {
        if (_from is { } from && (queue is null || Place(queue) != from)) End();
    }

    public void End() => _from = null;

    /// <summary>A song of no album is skipped alone.</summary>
    private static (string, string?) Place(Queue queue)
    {
        var at = (int)queue.CurrentIndex;
        return (queue.Id, queue.AlbumIds.ElementAtOrDefault(at) ?? queue.Items.ElementAtOrDefault(at));
    }
}
