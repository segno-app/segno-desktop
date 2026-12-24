using Segno.WinUI.Pages;

namespace Segno.WinUI.Services;

/// <summary>
/// The selected songs of the list on screen (album, playlist, search): a click selects one, Ctrl+click adds or
/// removes one, Shift+click selects the run from the last clicked song (Windows lists). Dragging a selected song
/// drags the whole selection, in list order; dragging any other song drags that one. A list is its songs'
/// <see cref="SongItem.Siblings"/>: a click in another list starts over.
/// </summary>
public static class SongSelection
{
    private static readonly HashSet<SongItem> Selected = [];
    private static IReadOnlyList<SongItem> _list = [];
    private static SongItem? _anchor;

    /// <summary>Raised when the selection changes, for the rows to redraw.</summary>
    public static event Action? Changed;

    public static int Count => Selected.Count;

    public static bool Contains(SongItem song) => Selected.Contains(song);

    public static void Click(SongItem song, bool ctrl, bool shift)
    {
        if (!ReferenceEquals(_list, song.Siblings))
        {
            Selected.Clear();
            _list = song.Siblings;
            _anchor = null;
        }
        if (shift && _anchor is not null && IndexOf(_anchor) is >= 0 and var from && IndexOf(song) is >= 0 and var to)
        {
            if (!ctrl) Selected.Clear();
            for (var i = Math.Min(from, to); i <= Math.Max(from, to); i++) Selected.Add(_list[i]);
        }
        else if (ctrl)
        {
            if (!Selected.Remove(song)) Selected.Add(song);
            _anchor = song;
        }
        else
        {
            Selected.Clear();
            Selected.Add(song);
            _anchor = song;
        }
        Changed?.Invoke();
    }

    /// <summary>The songs a drag or menu on <paramref name="song"/> acts on: the selection in list order when the
    /// song is part of it, else the song alone.</summary>
    public static IReadOnlyList<SongItem> For(SongItem song) =>
        Selected.Count > 1 && Selected.Contains(song) && ReferenceEquals(_list, song.Siblings)
            ? _list.Where(Selected.Contains).ToList()
            : [song];

    /// <summary>A reread kept some songs of a list and linked them anew: a selection in them stays.</summary>
    public static void Relinked(IReadOnlyList<SongItem> list)
    {
        if (!list.Any(Selected.Contains)) return;
        _list = list;
        Selected.IntersectWith(list);
        if (_anchor is not null && !list.Contains(_anchor)) _anchor = null;
        Changed?.Invoke();
    }

    /// <summary>At the end of a sign-in: each song holds its services.</summary>
    public static void Clear()
    {
        var had = Selected.Count > 0;
        Selected.Clear();
        _list = [];
        _anchor = null;
        if (had) Changed?.Invoke();
    }

    private static int IndexOf(SongItem song)
    {
        for (var i = 0; i < _list.Count; i++)
            if (ReferenceEquals(_list[i], song)) return i;
        return -1;
    }
}
