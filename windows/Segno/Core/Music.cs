using Segno.Client;

namespace Segno.Core;

/// <summary>A song of the live queue at its place. The same song at the same place is the same entry.</summary>
public sealed record QueueEntry(int Index, string SongId)
{
    /// <summary>Null while it is not read yet, or when it is gone from the library.</summary>
    public Song? Song { get; init; }

    public bool Gone { get; init; }

    public string? AlbumId { get; init; }
    public string Title => Song?.Title ?? (Gone ? "No longer in the library" : "");
    public long DurationMs => (long)(Song?.DurationMs ?? 0);

    public bool Equals(QueueEntry? other) => other is not null && other.Index == Index && other.SongId == SongId;

    public override int GetHashCode() => HashCode.Combine(Index, SongId);
}

/// <summary>The song at the queue's place, whichever device plays it.</summary>
public sealed record NowSong(int? Index, string SongId, string Title, string ArtistName, string? ArtistId, string? AlbumId,
    string AlbumName, string? CoverId, ulong DurationMs, int AlbumRating);

/// <summary>What the live queue is, as the core said last, and what the user can do with it. On the UI thread only.
/// It has no rules of its own: they are the core's.</summary>
public sealed class Music(ISegnoCore core, string ownDevice)
{
    private readonly Dictionary<string, int> _ratings = [];
    private Dictionary<string, Song> _songs = [];
    /// <summary>The songs of the queue that are gone from the library.</summary>
    private HashSet<string> _missing = [];

    public string OwnDevice => ownDevice;

    /// <summary>The queue, its song or state, the devices, the DJs' names, or whether an album is being skipped.</summary>
    public event Action? Changed;

    /// <summary>The stars of this album, or of any when it is null.</summary>
    public event Action<string?>? RatingChanged;

    public event Action? VolumeChanged;
    public event Action? ConnectionChanged;
    public event Action? VersionsChanged;
    public event Action<Notice>? Said;
    public event Action? ReadAgain;
    public event Action<Colour>? ColourChanged;

    public Live? Live { get; private set; }
    public Connection Connection { get; private set; } = Connection.Connecting;
    public Versions Versions { get; private set; } = Versions.Fit;

    /// <summary>A new list whenever a song or its place changed, else the same one.</summary>
    public IReadOnlyList<QueueEntry> Entries { get; private set; } = [];

    public NowSong? Now { get; private set; }

    /// <summary>Where the music is in the list: the song's row, or Segno's place while the song has none.</summary>
    public int? StandsAt => Now is { } now ? now.Index ?? (int?)Queue?.CurrentIndex : null;

    public double Volume { get; private set; } = 1;
    public bool Muted { get; private set; }
    public IReadOnlyList<Station> Stations { get; private set; } = [];

    /// <summary>The user's queues that have songs, the last one played first. The core keeps them up to date.</summary>
    public IReadOnlyList<EarlierQueue> Queues { get; private set; } = [];

    public void Take(Update update)
    {
        switch (update)
        {
            case Update.Live live:
                TakeLive(live.LiveValue);
                break;
            case Update.Songs songs:
                _songs = songs.SongsValue.ToDictionary(song => song.Id);
                _missing = [.. songs.Missing];
                MakeEntries();
                Follow();
                Changed?.Invoke();
                break;
            case Update.Queues queues:
                Queues = queues.QueuesValue;
                Changed?.Invoke();
                break;
            case Update.Rated rated:
                _ratings[rated.AlbumId] = rated.Rating;
                RatingChanged?.Invoke(rated.AlbumId);
                break;
            case Update.Volume volume:
                (Volume, Muted) = (volume.Level, volume.Muted);
                VolumeChanged?.Invoke();
                break;
            case Update.Connection connection:
                Connection = connection.ConnectionValue;
                if (Connection == Connection.Online)
                {
                    // What happened meanwhile comes with the pages that are read again now.
                    _ratings.Clear();
                    RatingChanged?.Invoke(null);
                }
                ConnectionChanged?.Invoke();
                break;
            case Update.Versions versions:
                Versions = versions.VersionsValue;
                VersionsChanged?.Invoke();
                break;
            case Update.Pressed pressed:
                if (pressed.Id != _skip) break;
                _skip = null;
                Changed?.Invoke();
                break;
            case Update.Notice notice:
                Said?.Invoke(notice.NoticeValue);
                break;
            case Update.ReadPageAgain:
                ReadAgain?.Invoke();
                break;
            case Update.Colour colour:
                ColourChanged?.Invoke(colour.ColourValue);
                break;
        }
    }

    private void TakeLive(Live live)
    {
        var before = Live?.Queue;
        Live = live;
        var queue = live.Queue;
        if (before?.Id != queue?.Id || !(before?.Items ?? []).AsSpan().SequenceEqual(queue?.Items ?? []))
        {
            // The songs that are new here come with the next Update.Songs.
            MakeEntries();
        }
        Follow();
        Changed?.Invoke();
    }

    private void MakeEntries()
    {
        var queue = Live?.Queue;
        Entries = queue is null ? [] : queue.Items.Select((id, index) =>
        {
            var song = _songs.GetValueOrDefault(id);
            return new QueueEntry(index, id)
            {
                Song = song,
                Gone = song is null && _missing.Contains(id),
                AlbumId = queue.AlbumIds.ElementAtOrDefault(index) ?? song?.AlbumId,
            };
        }).ToList();
    }

    private void Follow()
    {
        // This computer is ahead of Segno's view while it changes the song.
        if (Live?.Here is { } here && here.SongId != Live.Queue?.Now?.SongId && _songs.TryGetValue(here.SongId, out var song))
        {
            // The song does not say its album's stars.
            var rating = Live.Queue?.Now is { } told && told.AlbumId == song.AlbumId ? told.AlbumRating
                : Now?.AlbumId == song.AlbumId ? Now?.AlbumRating ?? 0 : 0;
            Now = new NowSong((int?)here.Index, song.Id, song.Title, song.ArtistName, song.ArtistId, song.AlbumId, song.AlbumName,
                song.CoverId, song.DurationMs, rating);
            return;
        }
        if (Live?.Queue is not { Now: { } now } queue)
        {
            Now = null;
            return;
        }
        var row = Live.Here is { } same && same.SongId == now.SongId ? same.Index : queue.CurrentIndex;
        Now = new NowSong((int?)row, now.SongId, now.Title, now.ArtistName, now.ArtistId, now.AlbumId, now.AlbumName,
            now.Cover?.Id, now.DurationMs, now.AlbumRating);
    }

    // ---- What is on ----

    public Queue? Queue => Live?.Queue;

    /// <summary>Here or anywhere. What this computer does is newer than what Segno says of it.</summary>
    public bool Plays => Live?.Here?.Playing ?? Queue?.State == QueueState.Playing;

    public bool PlaysHere => Live?.Here?.Playing == true;

    private Place? Place => Live?.Here?.Place ?? Live?.Place;

    public bool Runs => Place?.Running == true;

    public long PositionMs
    {
        get
        {
            if (Place is not { } place) return 0;
            var now = core.SteadyNow();
            var moved = place.Running && now > place.At ? now - place.At : 0;
            return (long)Math.Min(place.PositionMs + moved, DurationOf(place));
        }
    }

    public long DurationMs => Place is { } place ? (long)DurationOf(place) : (long)(Now?.DurationMs ?? 0);

    private ulong DurationOf(Place place) => place.DurationMs > 0 ? place.DurationMs : Now?.DurationMs ?? 0;

    /// <summary>The device the music comes from, or came from last, when it is another one than this computer.</summary>
    public Device? Output
    {
        get
        {
            if (Live is not { Here: null } live) return null;
            var id = live.Queue?.HolderId ?? live.PlayTargetId;
            return id == ownDevice ? null : live.Devices.FirstOrDefault(device => device.Id == id);
        }
    }

    /// <summary>The device that has the music, playing or paused. Nobody has it after a while.</summary>
    public string? Holder => Live?.Here is not null ? ownDevice : Queue?.HolderId;

    /// <summary>The device the music is on its way to after a Play On.</summary>
    public string? MovingTo => Live?.MovingToId;

    /// <summary>The choices of Play On, in the order they are shown.</summary>
    public Device[] Players => SegnoClientFfiMethods.PlayOn(Live?.Devices ?? [], ownDevice);

    /// <summary>At the end of the queue it would only be refused.</summary>
    public bool CanGoNext => Live?.CanGoNext == true;

    /// <summary>Previous and the seek bar: a queue that ran to its end has neither.</summary>
    public bool CanGoBack => Live?.CanGoBack == true;

    /// <summary>With a DJ, Dislike and Skip Album stand in for Shuffle and Repeat (REQ-QUE-07).</summary>
    public bool IsDj => Queue?.Station is not null;

    /// <summary>What a page or the view has. A press or another device may have changed it since.</summary>
    public int Rating(string albumId, int read) => _ratings.GetValueOrDefault(albumId, read);

    public void Rate(string albumId, int rating, int was) => core.Rate(albumId, (byte)rating, (byte)was);

    // ---- Presses ----

    /// <summary>Nobody has to wait for it: the core says what went wrong, and the live view shows the rest.</summary>
    public void Press(Press press) => core.Press(press);

    private ulong? _skip;

    /// <summary>From Skip Album or Dislike until the core has said what became of it. A second press meanwhile would skip the
    /// next album too (REQ-QUE-07).</summary>
    public bool Skips => _skip is not null;

    public void SkipAlbum() => Skip(new Press.SkipAlbum());

    public void Dislike(string albumId) => Skip(new Press.Dislike(albumId));

    private void Skip(Press press)
    {
        if (Skips) return;
        _skip = core.Press(press);
        Changed?.Invoke();
    }

    /// <summary>Pause while it plays, Play otherwise: the one button for both.</summary>
    public void PlayOrPause() => Press(Plays ? new Press.Pause() : new Press.Play());

    public void Load(Load what, int index = 0, long positionMs = 0) => Press(new Press.Load(what, (uint)index, (ulong)positionMs));

    /// <summary>Play On.</summary>
    public void Transfer(string deviceId) => Press(new Press.Transfer(deviceId));

    public void Remove(IReadOnlyList<QueueEntry> entries) => Press(new Press.Remove(Indices(entries), SongIds(entries)));

    /// <summary>Into the gap before <paramref name="gap"/> of the list on screen, as one block.</summary>
    public void Move(IReadOnlyList<QueueEntry> entries, int gap)
    {
        var sorted = entries.OrderBy(entry => entry.Index).ToList();
        if (Landing(gap, sorted.Select(entry => entry.Index).ToList()) is { } to)
            Press(new Press.Move(Indices(sorted), SongIds(sorted), (uint)to));
    }

    /// <summary>Where a group lands when it is dropped into a gap, counted without the group itself. Null: it would stay
    /// where it is.</summary>
    public static int? Landing(int gap, IReadOnlyList<int> indices)
    {
        if (indices.Count == 0) return null;
        var first = indices[0];
        var together = indices.Select((index, place) => index == first + place).All(same => same);
        if (together && gap >= first && gap <= first + indices.Count) return null;
        return gap - indices.Count(index => index < gap);
    }

    private static uint[] Indices(IReadOnlyList<QueueEntry> entries) => entries.Select(entry => (uint)entry.Index).ToArray();

    private static string[] SongIds(IReadOnlyList<QueueEntry> entries) => entries.Select(entry => entry.SongId).ToArray();

    // ---- The DJs ----

    private bool _stationsAsked;

    public string? StationName(string? id) => Stations.FirstOrDefault(station => station.Id == id)?.Name;

    /// <summary>A DJ whose name is not known yet may have been started on another device.</summary>
    public async Task LearnStationsAsync()
    {
        var unknown = IsDj && StationName(Queue?.Station) is null;
        if (_stationsAsked && unknown || !unknown)
        {
            _stationsAsked = unknown;
            return;
        }
        _stationsAsked = true;
        try
        {
            await ReadStationsAsync();
        }
        catch (ReadException)
        {
            // Its name stays unknown until the DJs are opened.
        }
    }

    public async Task ReadStationsAsync()
    {
        var stations = await core.Stations();
        if (stations.SequenceEqual(Stations)) return;
        Stations = stations;
        Changed?.Invoke();
    }
}
