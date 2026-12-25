using System.Collections.ObjectModel;
using Segno.Client;
using Segno.Core;
using Segno.WinUI.ViewModels;

namespace Segno.Tests;

/// <summary>Which rows of the queue stay when its songs change. One that does not fades out and in.</summary>
public sealed class QueueListTests
{
    /// <summary>"a2 b11 b21?": the second song of album a, the first songs of both discs of b, the last one not read yet.</summary>
    private static List<QueueEntry> Songs(string songs) => songs.Split(' ').Select((name, index) =>
    {
        var id = name.TrimEnd('?');
        var disc = id.Length > 2 ? (uint)(id[1] - '0') : 1;
        return new QueueEntry(index, id)
        {
            AlbumId = id[..1],
            Song = name != id ? null : new Song(id, $"Song {id}", id[..1], $"Album {id[..1]}", "Artist", "Artist", [], (uint)(id[^1] - '0'), disc,
                null, 2020, 60_000, null),
        };
    }).ToList();

    private static string Name(QueueRow row) => row switch
    {
        QueueAlbumHeader album => $"[{album.Album}]",
        QueueDiscHeader disc => $"[{disc.Title}]",
        _ => row.Entries[0].SongId,
    };

    /// <summary>The rows after the edit, with a + before each that is new.</summary>
    private static string After(string before, string after)
    {
        var rows = new ObservableCollection<QueueRow>(QueueList.Build(Songs(before)));
        var old = rows.ToList();
        QueueList.Merge(rows, QueueList.Build(Songs(after)));
        // Each stands for what it shows now, also when it was there before.
        Assert.Equal(QueueList.Build(Songs(after)).Select(row => (Name(row), string.Join(' ', row.Entries.Select(entry => entry.Index)))),
            rows.Select(row => (Name(row), string.Join(' ', row.Entries.Select(entry => entry.Index)))));
        return string.Join(' ', rows.Select(row => (old.Contains(row) ? "" : "+") + Name(row)));
    }

    [Theory]
    // One block: its songs come, go and move.
    [InlineData("a1 a2 a3", "a1 a2 a3 a4", "[Album a] a1 a2 a3 +a4")]
    [InlineData("a1 a2 a3 a4", "a2 a3 a4", "[Album a] a2 a3 a4")]
    [InlineData("a1 a2 a3", "a3 a1 a2", "[Album a] a3 a1 a2")]
    // It gets a second one, and loses it.
    [InlineData("a1 a2 a3 b1", "a1 a2 a3 b1 a4 a5 a6", "[Album a] a1 a2 a3 b1 +[Album a] +a4 +a5 +a6")]
    [InlineData("a1 a2 a3 b1 a4 a5 a6", "a1 a2 a3 b1", "[Album a] a1 a2 a3 b1")]
    [InlineData("a1 a2 a3 b1 a4 a5 a6", "b1 a4 a5 a6", "b1 [Album a] a4 a5 a6")]
    // With two only the one that changes is new.
    [InlineData("a1 a2 a3 b1 a4 a5 a6", "a1 a2 a3 b1 a5 a6 a7", "[Album a] a1 a2 a3 b1 +[Album a] a5 a6 +a7")]
    // The same songs twice.
    [InlineData("a1 a2 a3 b1 a1 a2 a3", "b2 a1 a2 a3 b1 a1 a2 a3", "+b2 [Album a] a1 a2 a3 b1 [Album a] a1 a2 a3")]
    // The headings of discs.
    [InlineData("a11 a12 a21 a22", "a12 a21 a22", "[Album a] [Disc 1] a12 [Disc 2] a21 a22")]
    [InlineData("a11 a12 a21 a22 b1", "a11 a12 a21 a22 b1 a31 a32 a33",
        "[Album a] [Disc 1] a11 a12 [Disc 2] a21 a22 b1 +[Album a] +a31 +a32 +a33")]
    public void OnlyWhatChangedIsNew(string before, string after, string rows) => Assert.Equal(rows, After(before, after));

    /// <summary>Its album's name and year stand over the songs in the queue and in Now Playing.</summary>
    [Theory]
    [InlineData("a1 a2 a3", "a1")]
    [InlineData("a4? a1? a2 a3", "a2")]
    [InlineData("a1? a2? a3?", null)]
    public void AnAlbumIsKnownByASongThatIsRead(string songs, string? read) => Assert.Equal(read, QueueList.ReadSong(Songs(songs))?.Id);

    [Theory]
    [InlineData("a1 a2 a3", "a4? a1 a2 a3", "[Album a] +a4 a1 a2 a3")]
    [InlineData("a4? a1 a2 a3", "a4 a1 a2 a3", "[Album a] +a4 a1 a2 a3")]
    [InlineData("a21 a22 a31 a32", "a20? a21 a22 a31 a32", "[Album a] [Disc 2] +a20 a21 a22 [Disc 3] a31 a32")]
    [InlineData("a21 a22 a31 a32", "a21 a22 a33? a31 a32", "[Album a] [Disc 2] a21 a22 +a33 [Disc 3] a31 a32")]
    public void ASongThatIsNotReadYetLeavesTheOthers(string before, string after, string rows) => Assert.Equal(rows, After(before, after));
}
