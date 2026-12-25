using System.Globalization;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;

namespace Segno.Tests;

public sealed class CoreTests
{
    /// <summary>For every group and gap of a short list: taking the group out and putting it in at the landing gives what
    /// the drop looks like, and null exactly when nothing would change.</summary>
    [Fact]
    public void AGroupLandsInTheGapItIsDroppedInto()
    {
        const int count = 6;
        for (var mask = 1; mask < 1 << count; mask++)
            for (var gap = 0; gap <= count; gap++)
            {
                var group = Enumerable.Range(0, count).Where(index => (mask >> index & 1) == 1).ToList();
                var rest = Enumerable.Range(0, count).Except(group).ToList();
                List<int> wanted = [.. rest.Where(index => index < gap), .. group, .. rest.Where(index => index >= gap)];
                if (Music.Landing(gap, group) is { } to)
                {
                    rest.InsertRange(to, group);
                    Assert.Equal(wanted, rest);
                }
                else Assert.Equal(Enumerable.Range(0, count), wanted);
            }
    }

    /// <summary>The core as far as <see cref="Music"/> presses it.</summary>
    public class PressedCore : System.Reflection.DispatchProxy
    {
        public readonly List<Press> Presses = [];

        protected override object? Invoke(System.Reflection.MethodInfo? method, object?[]? args)
        {
            Assert.Equal(nameof(ISegnoCore.Press), method?.Name);
            Presses.Add((Press)args![0]!);
            return (ulong)Presses.Count;
        }
    }

    [Theory]
    [InlineData(Outcome.Done)]
    [InlineData(Outcome.GivenUp)]
    [InlineData(Outcome.Failed)]
    public void OnlyItsOwnResultEndsASkip(Outcome outcome)
    {
        var core = System.Reflection.DispatchProxy.Create<ISegnoCore, PressedCore>();
        var music = new Music(core, "here");
        music.Press(new Press.Next());
        music.SkipAlbum();
        Assert.True(music.Skips);
        music.SkipAlbum();
        music.Dislike("album");
        Assert.Equal([new Press.Next(), new Press.SkipAlbum()], ((PressedCore)(object)core).Presses);

        music.Take(new Update.Notice(new Notice.QueueChanged()));
        music.Take(new Update.Pressed(1, Outcome.Failed));
        Assert.True(music.Skips);
        music.Take(new Update.Pressed(2, outcome));
        Assert.False(music.Skips);
        music.Dislike("album");
        Assert.True(music.Skips);
    }

    [Fact]
    public void ALengthIsRoundedAndAPlaceIsCut()
    {
        Assert.Equal("5:43", Formatting.SongLength(342_700));
        Assert.Equal("5:42", Formatting.SongLength(342_499));
        Assert.Equal("1:00:00", Formatting.SongLength(3_599_500));
        Assert.Equal("5:42", Formatting.SongPlace(342_999));
        Assert.Equal("2:14 of 5:43", Formatting.PlaceOfLength(134_900, 342_700));
    }

    [Theory]
    [InlineData("2026-12-23 14:00:30", "now")]
    [InlineData("2026-12-23 13:59", "a minute ago")]
    [InlineData("2026-12-23 13:46", "14 minutes ago")]
    [InlineData("2026-12-23 12:50", "an hour ago")]
    [InlineData("2026-12-23 00:00", "14 hours ago")]
    [InlineData("2026-12-22 23:59", "yesterday")]
    public void TimesAreFinerOnTheSameDay(string then, string words) =>
        Assert.Equal(words, Formatting.Ago(DateTimeOffset.Parse(then, CultureInfo.InvariantCulture), new DateTime(2026, 12, 23, 14, 0, 40)));

    [Fact]
    public void JustAfterMidnightItWasYesterday() =>
        Assert.Equal("yesterday", Formatting.Ago(new DateTime(2026, 12, 22, 23, 50, 0), new DateTime(2026, 12, 23, 0, 5, 0)));

    [Fact]
    public void ShelvesEndAtTheEdgeAndGapsStay()
    {
        for (var width = 420.0; width <= 2600; width++)
        {
            foreach (var (tile, gap) in new[] { (148.0, 24.0), (104.0, 18.0) })
            {
                var (count, size, spacing) = ShelfFit.Row(width, tile, gap);
                Assert.Equal(width, count * size + (count - 1) * spacing, 6);
                // Whole pixels leave less than one for each cover.
                Assert.InRange(spacing, gap, gap + count / Math.Max(1.0, count - 1));
                if (count >= 4) Assert.InRange(size, tile * 0.85, tile * 1.17);
            }
            var (columns, small, between, large) = ShelfFit.BesideLarge(width, 24, 42, 90, 14);
            Assert.Equal(large, 42 + 2 * small + 14, 6);
            if (columns > 1) Assert.Equal(width, large + 24 + columns * small + (columns - 1) * between, 6);
            if (columns > 1) Assert.InRange(between, 14, 14 + (columns + 2.0) / (columns - 1));
            if (columns >= 4) Assert.InRange(small, 90 * 0.85, 100);
        }
    }

    /// <summary>REQ-QUE-11, a step each second.</summary>
    [Fact]
    public void NowPlayingOpensByItself()
    {
        const int never = int.MaxValue;
        // The second it opens in, counted from the start of the music.
        static int Opens(int input = never, int behindFrom = never, int behindUntil = never, int coveredUntil = 0, int pausedUntil = 0)
        {
            var rule = new IdleRule();
            for (var second = 0; second < 300; second++)
            {
                var now = 5_000_000L + second * 1_000;
                if (second == input) rule.Input(now);
                if (rule.Step(now, second >= pausedUntil, second < behindFrom || second >= behindUntil, second < coveredUntil))
                    return second;
            }
            return never;
        }

        Assert.Equal(60, Opens());
        Assert.Equal(100, Opens(input: 40));
        Assert.Equal(90, Opens(pausedUntil: 30));
        Assert.Equal(15, Opens(behindFrom: 0));
        Assert.Equal(25, Opens(behindFrom: 10));
        Assert.Equal(60, Opens(behindFrom: 55));
        Assert.Equal(80, Opens(behindFrom: 10, behindUntil: 20));
        Assert.Equal(120, Opens(coveredUntil: 61));

        // Closed again, it waits as long as the first time.
        var again = new IdleRule();
        Assert.False(again.Step(0, true, true, false));
        Assert.True(again.Step(60_000, true, true, false));
        Assert.False(again.Step(61_000, false, true, false));
        Assert.False(again.Step(70_000, true, true, false));
        Assert.False(again.Step(129_000, true, true, false));
        Assert.True(again.Step(130_000, true, true, false));
    }

    /// <summary>REQ-SND-09.</summary>
    [Fact]
    public void AnOutputThatGoesAwayIsLostOnceAndOneThatTheUserChangesIsNot()
    {
        static bool[] Told(params (string? InUse, string There, long At)[] steps)
        {
            var outputs = new SoundOutputs();
            return [.. steps.Select(step => outputs.Lost(step.InUse, step.There.Split(' ').ToHashSet(), step.At))];
        }

        Assert.Equal([false, true, false], Told(("headset", "headset pc", 0), ("pc", "pc", 10), ("pc", "pc", 20)));
        Assert.Equal([false, false, true], Told(("headset", "headset pc", 0), ("pc", "headset pc", 10), ("pc", "pc", 900)));
        Assert.Equal([false, true, false], Told(("headset", "headset pc", 0), ("headset", "pc", 10), ("pc", "pc", 20)));
        Assert.Equal([false, false, false, true], Told(("headset", "headset pc tv", 0), ("tv", "headset pc tv", 10), ("pc", "headset pc tv", 20), ("pc", "pc tv", 30)));
        Assert.Equal([false, true], Told(("pc", "pc", 0), (null, "", 10)));
        // In again and out again.
        Assert.Equal([false, true, false, true], Told(("headset", "headset pc", 0), ("pc", "pc", 10), ("headset", "headset pc", 20), ("pc", "pc", 30)));

        // The user changes it, and pulls the other one out later.
        Assert.Equal([false, false, false], Told(("headset", "headset pc", 0), ("pc", "headset pc", 10), ("pc", "pc", 1_100)));
        // One that is not in use goes, and one comes.
        Assert.Equal([false, false, false], Told(("pc", "tv pc", 0), ("pc", "pc", 10), ("tv", "tv pc", 20)));
        // The start: the outputs come one by one.
        Assert.Equal([false, false, false], Told(("pc", "tv", 0), ("pc", "tv pc", 10), ("pc", "tv pc headset", 20)));
    }

    private sealed class Row(string key)
    {
        public string Key => key;
        public int Taken { get; set; }
    }

    [Fact]
    public void AMergedListIsTheNewOneAndKeepsItsRows()
    {
        var random = new Random(1);
        for (var round = 0; round < 300; round++)
        {
            List<Row> Make() => Enumerable.Range(0, random.Next(12)).Select(_ => new Row(((char)('a' + random.Next(6))).ToString())).ToList();
            var (shown, fresh) = (Make(), Make());
            var before = shown.ToList();
            ListMerge.Apply(shown, fresh, row => row.Key, (kept, _) => kept.Taken++);
            Assert.Equal(fresh.Select(row => row.Key), shown.Select(row => row.Key));
            var kept = before.GroupBy(row => row.Key)
                .Where(rows => rows.Count() == fresh.Count(row => row.Key == rows.Key)).Sum(rows => rows.Count());
            Assert.Equal(kept, shown.Count(before.Contains));
            Assert.All(shown.Where(before.Contains), row => Assert.Equal(1, row.Taken));
        }
    }

    /// <summary>REQ-QLT-05.</summary>
    [Theory]
    [InlineData("http://test-one:7440", true)]
    [InlineData("https://test-two/music", true)]
    [InlineData("http://localhost:4999", true)]
    [InlineData("http://music:7440", false)]
    [InlineData("https://test-one.example.com", false)]
    [InlineData("test-one", false)]
    public void ADevelopmentBuildSignsInToTestServersOnly(string address, bool may) =>
        Assert.Equal(may, AppPaths.IsTestServer(address, "test-one, test-two"));

    /// <summary>REQ-SES-09</summary>
    [Theory]
    [InlineData(Connection.WrongVersion, Versions.AppTooOld, "This app is too old for your Segno server. Update this app.")]
    [InlineData(Connection.WrongVersion, Versions.ServerTooOld, "Your Segno server is too old for this app. Update Segno on your server.")]
    [InlineData(Connection.NoAnswer, Versions.AppTooOld, "Segno is not answering. The app keeps trying by itself.")]
    [InlineData(Connection.ServerError, Versions.Fit, "Segno answers with an error. The app keeps trying by itself.")]
    public void NoConnectionHasItsReason(Connection connection, Versions versions, string words) =>
        Assert.Equal(words, Words.Unreachable(connection, versions));

    [Theory]
    [InlineData(AddFailure.NoAnswer, "Segno did not answer.")]
    [InlineData(AddFailure.Gone, "It has been removed from the library.")]
    [InlineData(AddFailure.Failed, "Segno gave an answer that the app does not understand.")]
    [InlineData(AddFailure.Empty, "There are no songs in it.")]
    public void WhatWasNotAddedHasItsReason(AddFailure why, string words) => Assert.Equal(words, Words.Of(new Notice.NotAdded(why)));

    [Fact]
    public void WithoutNamedServersOnlyThisComputerIsOne()
    {
        Assert.True(AppPaths.IsTestServer("http://[::1]:7440", ""));
        Assert.False(AppPaths.IsTestServer("http://test-one:7440", ""));
    }

    [Fact]
    public void ADevelopmentBuildSharesNothingWithTheInstalledOne()
    {
        Assert.EndsWith("Segno-development", AppPaths.DataDirectory);
        Assert.EndsWith("-development", AppPaths.CredentialName);
    }

    [Theory]
    [InlineData(null, 1280, 282)]
    [InlineData(null, 2560, 344)]
    [InlineData(500.0, 800, 360)]
    [InlineData(100.0, 1280, 260)]
    public void TheQueueColumnLeavesRoomForThePage(double? chosen, double window, double width) =>
        Assert.Equal(width, QueueColumnWidth.For(chosen, window));
}

public sealed class KeptFileTests : IDisposable
{
    private readonly string _folder = Directory.CreateTempSubdirectory("segno-kept-").FullName;

    private string FilePath => Path.Combine(_folder, "ui.json");

    public void Dispose()
    {
        try
        {
            Directory.Delete(_folder, recursive: true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            // It is in the folder for temporary files.
        }
    }

    /// <summary>As a virus scanner holds it: nobody else may open or replace it.</summary>
    private FileStream Hold(FileShare others = FileShare.None) => new(FilePath, FileMode.Open, FileAccess.Read, others);

    private void WhileHeldForAMoment(Action step)
    {
        var held = Hold();
        var moment = new Thread(() =>
        {
            Thread.Sleep(60);
            held.Dispose();
        });
        moment.Start();
        step();
        moment.Join();
    }

    [Fact]
    public void AFileInUseForAMomentIsReadAndWritten()
    {
        File.WriteAllText(FilePath, "old");
        var file = new KeptFile(FilePath);
        WhileHeldForAMoment(() => Assert.Equal("old", file.Read(text => text)));
        WhileHeldForAMoment(() => file.Write("new"));
        Assert.Equal("new", File.ReadAllText(FilePath));
    }

    [Fact]
    public void WhatCouldNotBeReadIsSetAsideNotWrittenOver()
    {
        File.WriteAllText(FilePath, "old");
        var file = new KeptFile(FilePath);
        using (Hold())
        {
            Assert.Null(file.Read(text => text));
            Assert.NotNull(Record.Exception(() => file.Write("new")));
        }
        Assert.Equal("old", File.ReadAllText(FilePath));
        file.Write("new");
        file.Write("newer");
        Assert.Equal("newer", File.ReadAllText(FilePath));
        Assert.Equal("old", File.ReadAllText(FilePath + ".bad"));

        var unclear = new KeptFile(FilePath);
        Assert.Null(unclear.Read<string>(_ => throw new FormatException()));
        unclear.Write("newest");
        Assert.Equal("newer", File.ReadAllText(FilePath + ".bad-2"));
        Assert.Equal("old", File.ReadAllText(FilePath + ".bad"));
    }

    [Fact]
    public void AnInstallIdThatCannotBeReadIsReplacedForThisRunOnly()
    {
        var id = ThisComputer.InstallId(new KeptFile(FilePath));
        var file = new KeptFile(FilePath);
        // It cannot be read, but it could be replaced.
        using (Hold(FileShare.Delete)) Assert.NotEqual(id, ThisComputer.InstallId(file));
        Assert.Equal(id, ThisComputer.InstallId(new KeptFile(FilePath)));

        File.WriteAllText(FilePath, "no id");
        var made = ThisComputer.InstallId(new KeptFile(FilePath));
        Assert.Equal(made, ThisComputer.InstallId(new KeptFile(FilePath)));
    }
}

public sealed class ListMergeTests
{
    private sealed record Row(string Song, string Mark);

    /// <summary>With one of two equal songs gone nobody can say which: a selected row must not come to stand for the other.</summary>
    [Fact]
    public void OfEqualRowsNoneIsKeptWhenOneGoes()
    {
        List<Row> rows = [new("a", "old"), new("b", "old"), new("a", "old")];
        ListMerge.Apply(rows, [new("b", "new"), new("a", "new")], row => row.Song, (_, _) => { });
        Assert.Equal([new("b", "old"), new("a", "new")], rows);
    }

    [Fact]
    public void EqualRowsStayWhenNoneGoes()
    {
        List<Row> rows = [new("a", "old"), new("b", "old"), new("a", "old")];
        ListMerge.Apply(rows, [new("a", "new"), new("a", "new"), new("b", "new")], row => row.Song, (_, _) => { });
        Assert.Equal([new("a", "old"), new("a", "old"), new("b", "old")], rows);
    }
}
