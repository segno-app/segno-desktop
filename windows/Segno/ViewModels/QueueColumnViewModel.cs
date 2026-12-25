using System.Collections.ObjectModel;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Pages;
using Segno.WinUI.Services;

namespace Segno.WinUI.ViewModels;

/// <summary>
/// The queue column: the live queue as album blocks, disc headers and songs, grouped by the core and never sorted. Edits go to the core.
/// </summary>
public sealed class QueueColumnViewModel : ViewModelBase
{
    private readonly AppServices _services;
    private IReadOnlyList<QueueEntry> _built = [];
    private string? _builtQueue;

    public QueueColumnViewModel(AppServices services)
    {
        _services = services;
        Music.Changed += OnChanged;
        Rebuild();
    }

    private Music Music => _services.Music;

    public ObservableCollection<QueueRow> Rows { get; } = [];
    public bool IsEmpty => Rows.Count == 0;

    /// <summary>"26 songs · 2h 4m" beside the pane's title.</summary>
    public string Summary => _built.Count == 0 ? ""
        : $"{Formatting.Count(_built.Count, "song", "songs")} · {Formatting.Collection(_built.Sum(entry => entry.DurationMs))}";

    /// <summary>Asks the view to bring the current song to the middle (Ctrl+L, a new live queue).</summary>
    public event Action? CentreCurrentRequested;

    /// <summary>Around an edit of <see cref="Rows"/> within the same queue: the view keeps its selection and focus.</summary>
    public event Action? RowsChanging;
    public event Action? RowsChanged;

    public void CentreCurrent() => CentreCurrentRequested?.Invoke();

    private void OnChanged()
    {
        if (ReferenceEquals(Music.Entries, _built) && Music.Queue?.Id == _builtQueue) MarkCurrent();
        else Rebuild();
    }

    private void Rebuild()
    {
        var queue = Music.Queue?.Id;
        var newQueue = _built.Count == 0 || Music.Entries.Count == 0 || queue != _builtQueue;
        _builtQueue = queue;
        _built = Music.Entries;
        if (newQueue)
        {
            Rows.Clear();
            foreach (var row in QueueList.Build(_built)) Rows.Add(row);
        }
        else
        {
            RowsChanging?.Invoke();
            QueueList.Merge(Rows, QueueList.Build(_built));
        }
        MarkCurrent();
        if (!newQueue) RowsChanged?.Invoke();
        Raise(nameof(IsEmpty));
        Raise(nameof(Summary));
        if (newQueue) CentreCurrent();
    }

    private void MarkCurrent() => MarkCurrent(Rows, Music);

    public static void MarkCurrent(IEnumerable<QueueRow> rows, Music music)
    {
        var current = music.Now?.Index;
        var mark = PlayingMark.Of(music);
        foreach (var row in rows.OfType<QueueSongRow>()) row.Show(row.Index == current ? mark : null);
    }

    // ---- Actions ----

    public void Play(QueueSongRow row) => Music.Press(new Press.Jump((uint)row.Index, row.Entry.SongId));

    public void Remove(IEnumerable<QueueRow> rows)
    {
        var entries = EntriesOf(rows);
        if (entries.Count > 0) Music.Remove(entries);
    }

    /// <summary>Right after the playing song, as one block; that one stays where it is.</summary>
    public void PlayNext(IEnumerable<QueueRow> rows)
    {
        if (Music.StandsAt is not { } now) return;
        Music.Move(EntriesOf(rows).Where(entry => entry.Index != now).ToList(), now + 1);
    }

    private static IReadOnlyList<QueueEntry> EntriesOf(IEnumerable<QueueRow> rows) =>
        rows.SelectMany(row => row.Entries).Distinct().OrderBy(entry => entry.Index).ToList();

    /// <summary>A drop into the gap before the song at <paramref name="gap"/>: songs of the queue move, music from the
    /// library goes in.</summary>
    public void Drop(AppDrag drag, int gap)
    {
        if (drag.IsMove) Music.Move(drag.Entries, gap);
        else if (drag.Songs is { } songs) _services.Actions.Insert(songs, gap);
    }

    /// <summary>A drop on the empty queue only adds. Nothing starts, and a DJ stays on.</summary>
    public void DropToAdd(AppDrag drag)
    {
        if (drag.Songs is { } songs) _services.Actions.AddToQueue(songs);
    }

    /// <summary>A new queue of the songs from this header on.</summary>
    public void NewQueueFromHere(QueueRow row)
    {
        if (row.Entries.FirstOrDefault() is not { } first) return;
        Music.Load(new Load.Songs(Music.Entries.Skip(first.Index).Select(entry => entry.SongId).ToArray(), null));
    }
}
