namespace Segno.Core;

/// <summary>
/// When Now Playing opens by itself (REQ-QUE-11): after a minute without input in the app's window, in the background after
/// 15 seconds at most. The wait begins when the music does, and anew after each input and each time Now Playing closes.
/// Times are in milliseconds of any steady clock.
/// </summary>
public sealed class IdleRule
{
    public const long InFront = 60_000, Behind = 15_000;

    private long? _due;
    private bool _front = true;

    /// <summary>A click, a key or a turn of the wheel in the window.</summary>
    public void Input(long now)
    {
        if (_due is not null) _due = now + Wait;
    }

    /// <summary>Whether to open it now. <paramref name="may"/>: music plays, the window shows something else, and the setting
    /// is on. <paramref name="covered"/>: a menu or dialog is open, and the wait begins anew.</summary>
    public bool Step(long now, bool may, bool front, bool covered)
    {
        if (!may)
        {
            _due = null;
            _front = front;
            return false;
        }
        if (front != _front)
        {
            _front = front;
            _due = front ? now + InFront : Math.Min(_due ?? long.MaxValue, now + Behind);
        }
        _due ??= now + Wait;
        if (now < _due) return false;
        _due = covered ? now + Wait : null;
        return !covered;
    }

    private long Wait => _front ? InFront : Behind;
}
