using System.Collections.ObjectModel;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Pages;
using Segno.WinUI.Services;

namespace Segno.WinUI.ViewModels;

/// <summary>A row of the queue column: the entries it stands for (a header stands for its songs).</summary>
public abstract class QueueRow(IReadOnlyList<QueueEntry> entries) : ViewModelBase
{
    public IReadOnlyList<QueueEntry> Entries { get; private set; } = entries;

    /// <summary>What makes it the same row after an edit: its songs and their place in a block, not their place
    /// in the queue.</summary>
    public virtual string Key => $"{GetType().Name}:{string.Join(',', Entries.Select(entry => entry.SongId))}";

    /// <summary>The row stays; it takes over what the new version of it stands for.</summary>
    public virtual void Take(QueueRow fresh) => Entries = fresh.Entries;
}

/// <summary>The heading of an album block or of a disc in it. It stays while songs come and go under it.</summary>
/// <param name="only">The album has no other block in the list. Of several nobody can say which one is which after an edit: they
/// are the same only with the same songs.</param>
public abstract class QueueHeader(IReadOnlyList<QueueEntry> entries, bool only) : QueueRow(entries)
{
    public override string Key => only ? $"{GetType().Name}:{Entries[0].AlbumId}" : base.Key;

    public override void Take(QueueRow fresh)
    {
        base.Take(fresh);
        Raise("");
    }
}

/// <summary>A block of 3+ songs of one album in a row: 44 cover, album, "artist · 2021 · 42m".</summary>
public sealed class QueueAlbumHeader(IReadOnlyList<QueueEntry> entries, bool only) : QueueHeader(entries, only)
{
    /// <summary>One that is read: a song that just came in at the top may not be yet.</summary>
    private Song? Read => Entries.Select(entry => entry.Song).FirstOrDefault(song => song is not null);

    public string AlbumId => Entries[0].AlbumId!;
    public string Album => Read?.AlbumName ?? "";
    public override string ToString() => $"Album {Album}";

    public string? CoverId => Read?.CoverId;
    public string? ArtistId => Read?.ArtistId;

    public Controls.AlbumFacts Facts => new(Read?.AlbumArtistName,
        Formatting.Year(Read?.Year), Formatting.Collection(Entries.Sum(entry => entry.DurationMs)));
}

/// <summary>"Disc 2 · Live" inside a multi-disc block, with the disc's length.</summary>
public sealed class QueueDiscHeader(IReadOnlyList<QueueEntry> entries, bool only, int disc) : QueueHeader(entries, only)
{
    public string Title => Formatting.Facts($"Disc {disc}", Entries.Select(entry => entry.Song?.DiscSubtitle).FirstOrDefault(title => title is { Length: > 0 }));
    public override string Key => $"{base.Key}:{disc}";
    public override string ToString() => Title;
    public string Length => Formatting.Collection(Entries.Sum(entry => entry.DurationMs));
}

/// <summary>A song: in a block (30, number · title · length) or loose (36, 30 cover · title over "artist · album").</summary>
public sealed class QueueSongRow(QueueEntry entry, int index, bool inBlock, string? blockArtist) : QueueRow([entry])
{
    private PlayingMark? _mark;

    public QueueEntry Entry => Entries[0];
    public int Index { get; private set; } = index;
    public bool InBlock => inBlock;
    public bool IsLoose => !inBlock;
    public string Number => Entry.Song?.Track is { } track and > 0 ? track.ToString() : "–";
    public string Title => Entry.Title;

    public override string Key => $"{InBlock}:{Entry.SongId}:{Title}:{Length}:{BlockArtist}";

    public override void Take(QueueRow fresh)
    {
        base.Take(fresh);
        Index = ((QueueSongRow)fresh).Index;
    }

    /// <summary>What a screen reader says for the row (the list item's name).</summary>
    public override string ToString() => _mark is { } mark ? $"{Title}, {Length}, {mark.Words}" : $"{Title}, {Length}";
    public string? CoverId => Entry.Song?.CoverId;
    public string Length => Formatting.SongLength(Entry.Song is null ? null : Entry.DurationMs);
    public string? AlbumId => Entry.AlbumId;
    public string? ArtistId => Entry.Song?.ArtistId;

    /// <summary>A compilation's song in a block adds its artist.</summary>
    public string BlockArtist => inBlock && Entry.Song?.ArtistName is { Length: > 0 } artist && artist != blockArtist ? artist : "";

    public string LooseDetail => Formatting.Facts(Entry.Song?.ArtistName, Entry.Song?.AlbumName);

    public string CurrentGlyph => _mark?.Glyph ?? "";
    public bool IsCurrent => _mark is not null;
    public bool ShowsNumber => !IsCurrent;

    public bool CurrentIsLocal => _mark?.IsHere == true;

    public void Show(PlayingMark? mark)
    {
        if (mark == _mark) return;
        _mark = mark;
        foreach (var name in new[] { nameof(CurrentGlyph), nameof(IsCurrent), nameof(ShowsNumber), nameof(CurrentIsLocal) })
            Raise(name);
    }
}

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
            foreach (var row in Build(_built)) Rows.Add(row);
        }
        else
        {
            RowsChanging?.Invoke();
            Merge(Rows, Build(_built));
        }
        MarkCurrent();
        if (!newQueue) RowsChanged?.Invoke();
        Raise(nameof(IsEmpty));
        Raise(nameof(Summary));
        if (newQueue) CentreCurrent();
    }

    /// <summary>Which songs form an album block and which stand alone: the core's rule.</summary>
    public static Part[] PartsOf(IReadOnlyList<QueueEntry> queue) =>
        SegnoClientFfiMethods.QueueParts(queue.Select(entry => entry.AlbumId).ToArray());

    /// <summary>The rows for the whole queue: blocks, disc headers, songs.</summary>
    public static List<QueueRow> Build(IReadOnlyList<QueueEntry> queue) => Build(queue, PartsOf(queue));

    public static List<QueueRow> Build(IReadOnlyList<QueueEntry> queue, IEnumerable<Part> parts)
    {
        var rows = new List<QueueRow>();
        var all = parts.ToList();
        var blocks = all.Where(part => part.IsAlbum).CountBy(part => queue[(int)part.Start].AlbumId!).ToDictionary();
        foreach (var part in all)
        {
            var i = (int)part.Start;
            if (part.IsAlbum)
            {
                var block = queue.Skip(i).Take((int)part.Count).ToList();
                var only = blocks[block[0].AlbumId!] == 1;
                rows.Add(new QueueAlbumHeader(block, only));
                var numbers = block.Select(entry => entry.Song?.Disc ?? 1).ToList();
                // Only where the songs of each disc stand together: shuffled, a disc would have several.
                var discs = numbers.Distinct().Count() is > 1 and var count
                    && numbers.Zip(numbers.Skip(1)).Count(pair => pair.First != pair.Second) == count - 1;
                var artist = block[0].Song?.AlbumArtistName;
                var k = 0;
                while (k < block.Count)
                {
                    var disc = block[k].Song?.Disc ?? 1;
                    var discEnd = k;
                    while (discEnd < block.Count && (block[discEnd].Song?.Disc ?? 1) == disc) discEnd++;
                    if (discs) rows.Add(new QueueDiscHeader(block.Skip(k).Take(discEnd - k).ToList(), only, (int)disc));
                    for (var m = k; m < discEnd; m++) rows.Add(new QueueSongRow(block[m], i + m, true, artist));
                    k = discEnd;
                }
            }
            else
            {
                rows.Add(new QueueSongRow(queue[i], i, false, null));
            }
        }
        return rows;
    }

    /// <summary>Brings <paramref name="rows"/> to <paramref name="fresh"/> by changing only what differs
    /// (<see cref="ListMerge"/>): a new version of the same queue (every track write brings one) changes nothing, so the
    /// list does not jump on a track change.</summary>
    public static void Merge(ObservableCollection<QueueRow> rows, IReadOnlyList<QueueRow> fresh) =>
        ListMerge.Apply(rows, fresh, row => row.Key, (row, now) => row.Take(now));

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
