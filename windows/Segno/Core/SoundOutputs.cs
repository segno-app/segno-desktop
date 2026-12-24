namespace Segno.Core;

/// <summary>
/// Tells a sound output that went away from one that the user changed (REQ-SND-09). The names are Windows', which an
/// output keeps when it comes back. Times are in milliseconds of any steady clock.
/// </summary>
public sealed class SoundOutputs
{
    /// <summary>Windows may name the next output first, and take the old one away only then. Whoever changes the output and
    /// pulls the old one out within that time gets a pause too many, which is better than one too few.</summary>
    public const long Moment = 1_000;

    private string? _last;
    /// <summary>Those that were in use until a moment ago. Windows may change its mind twice in that time.</summary>
    private readonly List<(string Output, long At)> _left = [];

    /// <summary>True once for each output in use that went away.</summary>
    public bool Lost(string? inUse, IReadOnlySet<string> there, long now)
    {
        if (inUse is not null && !there.Contains(inUse)) inUse = null;
        if (_last is not null && _last != inUse) _left.Add((_last, now));
        _last = inUse;
        _left.RemoveAll(one => now - one.At > Moment);
        if (_left.TrueForAll(one => there.Contains(one.Output))) return false;
        _left.Clear();
        return true;
    }
}
