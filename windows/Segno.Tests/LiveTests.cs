using System.Collections.Concurrent;
using Segno.Core;
using Segno.Client;

namespace Segno.Tests;

/// <summary>What the queue column does, against a real Segno. Silent. Only with SEGNO_APP_LIVE = user:password@address of a
/// test server (scripts/check-live.ps1).</summary>
public sealed class LiveTests
{
    private sealed class Updates : Listener
    {
        public readonly BlockingCollection<Update> Waiting = [];
        public void Update(Update update) => Waiting.Add(update);
    }

    [Fact]
    public async Task TheQueueIsEditedAsItIsShown()
    {
        var live = Environment.GetEnvironmentVariable("SEGNO_APP_LIVE") ?? "";
        Assert.SkipWhen(live.Length == 0, "SEGNO_APP_LIVE is not set");
        var (at, colon) = (live.LastIndexOf('@'), live.IndexOf(':'));
        var device = new ThisDevice("segno-windows-live", "Segno for Windows test", "windows", null, "segno-windows", "Segno for Windows", "0", false);
        var address = SegnoClientFfiMethods.PlainAddress(live[(at + 1)..], device)!;
        Assert.True(AppPaths.MaySignIn(address));
        var session = await SegnoClientFfiMethods.SignIn(address, live[..colon], live[(colon + 1)..at], device);
        var folder = Path.Combine(Path.GetTempPath(), $"segno-live-{Environment.ProcessId}");
        var updates = new Updates();
        try
        {
            using var core = SegnoCore.Start(new Account(address, session.ServerId, session.UserId, folder, Path.Combine(folder, "cache")),
                session.Token, device, true, updates);
            var music = new Music(core, session.DeviceId);

            var said = new List<string>();
            music.Said += notice => said.Add(Words.Of(notice));

            var results = new Dictionary<ulong, (Outcome Outcome, int Said, List<string> Shown)>();

            void Until(string what, Func<bool> holds)
            {
                var end = DateTime.UtcNow.AddSeconds(15);
                while (!holds())
                {
                    Assert.True(DateTime.UtcNow < end, $"{what}: now {music.Now?.Index}, runs {music.Runs}, {music.PositionMs} ms, notices: {string.Join(", ", said)}");
                    if (!updates.Waiting.TryTake(out var update, 200)) continue;
                    music.Take(update);
                    if (update is Update.Pressed pressed) results.Add(pressed.Id, (pressed.Outcome, said.Count, Shown()));
                }
            }

            List<string> Shown() => music.Entries.Select(entry => entry.SongId).ToList();

            Until("online", () => music.Connection == Connection.Online);
            var albums = (await core.FirstAlbums(AlbumOrder.Title, 200)).Where(album => album.SongCount is >= 5 and <= 20).Take(2).ToList();
            var first = (await core.Album(albums[0].Id)).Songs.Select(song => song.Id).ToList();
            var second = (await core.Album(albums[1].Id)).Songs.Select(song => song.Id).ToList();

            music.Load(new Load.Album(albums[0].Id));
            Until("the album plays", () => Shown().SequenceEqual(first) && music.Runs && music.PlaysHere);
            Until("its songs are read", () => music.Entries.All(entry => entry.Song is not null));

            music.Press(new Press.Insert(new Songs.Ids([.. second]), 2, first[1], first[2]));
            List<string> wanted = [.. first[..2], .. second, .. first[2..]];
            Until("the other album goes into the gap", () => Shown().SequenceEqual(wanted));

            // Two songs that are not neighbours, to the end.
            music.Move([music.Entries[1], music.Entries[3]], music.Entries.Count);
            wanted = [.. wanted.Where((_, index) => index is not (1 or 3)), wanted[1], wanted[3]];
            Until("the group moves", () => Shown().SequenceEqual(wanted));

            music.Remove([music.Entries[2], music.Entries[^1]]);
            wanted.RemoveAt(wanted.Count - 1);
            wanted.RemoveAt(2);
            Until("both are gone", () => Shown().SequenceEqual(wanted));

            // Three edits at once, and the second one names a song that is not there. Only that one fails.
            var moves = core.Press(new Press.Move([0], [wanted[0]], 2));
            var fails = core.Press(new Press.Remove([1], ["so_none"]));
            var removes = core.Press(new Press.Remove([(uint)wanted.Count - 1], [wanted[^1]]));
            List<string> moved = [.. wanted[1..3], wanted[0], .. wanted[3..]];
            wanted = moved[..^1];
            Assert.Empty(said);
            Until("each has its result", () => results.ContainsKey(moves) && results.ContainsKey(fails) && results.ContainsKey(removes));
            Assert.Equal((Outcome.Done, Outcome.Failed, Outcome.Done), (results[moves].Outcome, results[fails].Outcome, results[removes].Outcome));
            // The change is shown and the notice given before the result comes.
            Assert.Equal(moved, results[moves].Shown);
            Assert.Equal(1, results[fails].Said);
            Assert.Equal(wanted, results[removes].Shown);
            Assert.Equal(wanted, Shown());
            Assert.Equal([Words.Of(new Notice.QueueChanged())], said);

            music.Press(new Press.Jump(3, wanted[3]));
            Until("the song plays", () => music.Now is { Index: 3 } now && now.SongId == wanted[3] && music.Runs);
            music.PlayOrPause();
            Until("it is paused", () => !music.Plays);
            Assert.True(core.Quit(3000));
        }
        finally
        {
            await SegnoClientFfiMethods.SignOut(address, session.Token, device);
            if (Directory.Exists(folder)) Directory.Delete(folder, recursive: true);
        }
    }
}
