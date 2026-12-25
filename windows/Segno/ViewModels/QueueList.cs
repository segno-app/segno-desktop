using System.Collections.ObjectModel;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;

namespace Segno.WinUI.ViewModels;

/// <summary>What stands under an album's name in the queue; any of the three may be missing.</summary>
public sealed record AlbumFacts(string? Artist, string? Year, string? Length);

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

/// <summary>The heading of an album block or of a disc in it.</summary>
public abstract class QueueHeader(IReadOnlyList<QueueEntry> entries) : QueueRow(entries)
{
    public string AlbumId => Entries[0].AlbumId!;

    /// <summary>What makes it the same row where its album has one block: it stays while songs come and go under it.</summary>
    public virtual string AlbumKey => $"{GetType().Name}:{AlbumId}";

    public override void Take(QueueRow fresh)
    {
        base.Take(fresh);
        Raise("");
    }
}

/// <summary>A block of 3+ songs of one album in a row: 44 cover, album, "artist · 2021 · 42m".</summary>
public sealed class QueueAlbumHeader(IReadOnlyList<QueueEntry> entries) : QueueHeader(entries)
{
    private Song? Read => QueueList.ReadSong(Entries);

    public string Album => Read?.AlbumName ?? "";
    public override string ToString() => $"Album {Album}";

    public string? CoverId => Read?.CoverId;
    public string? ArtistId => Read?.ArtistId;

    public AlbumFacts Facts => new(Read?.AlbumArtistName,
        Formatting.Year(Read?.Year), Formatting.Collection(Entries.Sum(entry => entry.DurationMs)));
}

/// <summary>"Disc 2 · Live" inside a multi-disc block, with the disc's length.</summary>
public sealed class QueueDiscHeader(IReadOnlyList<QueueEntry> entries, int disc) : QueueHeader(entries)
{
    public string Title => Formatting.Facts($"Disc {disc}", Entries.Select(entry => entry.Song?.DiscSubtitle).FirstOrDefault(title => title is { Length: > 0 }));
    public override string AlbumKey => $"{base.AlbumKey}:{disc}";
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

/// <summary>The rows for a list of songs, and how rows on screen become those of its next version.</summary>
public static class QueueList
{
    /// <summary>Which songs form an album block and which stand alone: the core's rule.</summary>
    public static Part[] PartsOf(IReadOnlyList<QueueEntry> queue) =>
        SegnoClientFfiMethods.QueueParts(queue.Select(entry => entry.AlbumId).ToArray());

    /// <summary>The first of an album's songs that is read, for what they have in common: one that just came in at the top may
    /// not be read yet.</summary>
    public static Song? ReadSong(IEnumerable<QueueEntry> album) => album.Select(entry => entry.Song).FirstOrDefault(song => song is not null);

    /// <summary>The rows for the whole queue: blocks, disc headers, songs.</summary>
    public static List<QueueRow> Build(IReadOnlyList<QueueEntry> queue) => Build(queue, PartsOf(queue));

    public static List<QueueRow> Build(IReadOnlyList<QueueEntry> queue, IEnumerable<Part> parts)
    {
        var rows = new List<QueueRow>();
        foreach (var part in parts)
        {
            var i = (int)part.Start;
            if (part.IsAlbum)
            {
                var block = queue.Skip(i).Take((int)part.Count).ToList();
                rows.Add(new QueueAlbumHeader(block));
                var numbers = DiscsOf(block);
                // Only where the songs of each disc stand together: shuffled, a disc would have several.
                var discs = numbers.Distinct().Count() is > 1 and var count
                    && numbers.Zip(numbers.Skip(1)).Count(pair => pair.First != pair.Second) == count - 1;
                var artist = ReadSong(block)?.AlbumArtistName;
                var k = 0;
                while (k < block.Count)
                {
                    var disc = numbers[k];
                    var discEnd = k;
                    while (discEnd < block.Count && numbers[discEnd] == disc) discEnd++;
                    if (discs) rows.Add(new QueueDiscHeader(block.Skip(k).Take(discEnd - k).ToList(), disc));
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

    /// <summary>The disc of each song. One that is not read yet counts to the disc of the song above it, at the top to that of
    /// the first song that is read.</summary>
    private static List<int> DiscsOf(IReadOnlyList<QueueEntry> block)
    {
        var disc = (int)(ReadSong(block)?.Disc ?? 1);
        return block.Select(entry => disc = entry.Song is { } song ? (int)(song.Disc ?? 1) : disc).ToList();
    }

    /// <summary>Brings <paramref name="rows"/> to <paramref name="fresh"/> by changing only what differs
    /// (<see cref="ListMerge"/>): a new version of the same queue (every track write brings one) changes nothing, so the
    /// list does not jump on a track change.</summary>
    public static void Merge(ObservableCollection<QueueRow> rows, IReadOnlyList<QueueRow> fresh)
    {
        // Of several blocks of an album nobody can say which one is which after an edit: they are the same with the same songs.
        var several = SeveralIn(rows).Concat(SeveralIn(fresh)).ToHashSet();
        ListMerge.Apply(rows, fresh, row => row is QueueHeader header && !several.Contains(header.AlbumId) ? header.AlbumKey : row.Key,
            (row, now) => row.Take(now));
    }

    /// <summary>The albums with more than one block.</summary>
    private static IEnumerable<string> SeveralIn(IEnumerable<QueueRow> rows) =>
        rows.OfType<QueueAlbumHeader>().CountBy(header => header.AlbumId).Where(album => album.Value > 1).Select(album => album.Key);
}
