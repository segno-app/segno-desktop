using Segno.Core;
using Segno.Client;
using Segno.WinUI.Pages;
using Segno.WinUI.Services;
using Segno.WinUI.Threading;

namespace Segno.WinUI.ViewModels;

/// <summary>An album a DJ will not play again, as the message about it says it.</summary>
public sealed record Disliked(string StationId, string StationName, string AlbumId, string AlbumName);

/// <summary>
/// What the player bar, Now Playing and the shell's commands show and do about the live queue: the song wherever it
/// plays, its time at 4 Hz, the transport, the output, the DJ's buttons and what an action says back. Reads
/// <see cref="Segno.Core.Music"/>; every action is a press of the core.
/// </summary>
public sealed class PlaybackViewModel : ViewModelBase
{
    private static readonly TimeSpan PillTime = TimeSpan.FromSeconds(4);

    /// <summary>How long the message about a dislike offers Undo.</summary>
    private static readonly TimeSpan ToastTime = TimeSpan.FromSeconds(8);

    private readonly AppServices _services;
    private readonly DispatcherTimer _clock;
    private bool _stopped;
    private double? _scrub;
    private string? _scrubbedSong;
    private string? _pill;
    private int _pills;
    private int _toasts;
    private Disliked? _toast;
    private bool _undone;

    /// <summary>What the last dislike was about: Segno's yes names only the album.</summary>
    private Disliked? _disliking;

    private readonly SkipWait _skip = new();
    private int _skips;

    public PlaybackViewModel(AppServices services)
    {
        _services = services;
        _clock = new DispatcherTimer(TimeSpan.FromMilliseconds(250), (_, _) => RaiseTime());
        Music.Changed += Refresh;
        Music.VolumeChanged += RaiseVolume;
        Music.Said += notice =>
        {
            // Skipped, NotRated and NotAdded are no answer to a press of the player.
            if (notice is not (Notice.Disliked or Notice.Skipped or Notice.NotRated or Notice.NotAdded)) EndSkip();
            if (notice is not Notice.Disliked taken) Say(Words.Of(notice));
            else if (_disliking is { } what && what.AlbumId == taken.AlbumId) ShowToast(what, undone: false);
        };

        TogglePlay = new RelayCommand(Music.PlayOrPause, () => CanPlay);
        Next = new RelayCommand(() => Music.Press(new Press.Next()), () => Music.CanGoNext);
        Previous = new RelayCommand(() => Music.Press(new Press.Previous()), () => Music.CanGoBack);
        ToggleMute = new RelayCommand(() => SetVolume(Music.Volume, !Music.Muted));
        SkipAlbum = new RelayCommand(() => PressSkip(new Press.SkipAlbum()), () => CanSkip && HasEntry);
        Dislike = new RelayCommand(DislikeAlbum, () => CanSkip && AlbumId is not null);
        UndoDislike = new RelayCommand(() => _ = UndoAsync());
        Refresh();
    }

    private Music Music => _services.Music;

    // ---- The song ----

    public NowSong? Entry => Music.Now;
    public bool HasEntry => Entry is not null;
    public string Title => Entry?.Title ?? "";
    public string Artist => Entry?.ArtistName ?? "";
    public string AlbumName => Entry?.AlbumName ?? "";
    public string? AlbumId => Entry?.AlbumId;
    public string? CoverId => Entry?.CoverId;
    public string? ArtistId => Entry?.ArtistId;

    /// <summary>The next song's cover (Now Playing prefetches it when it is another album's).</summary>
    public string? NextCoverId => Music.StandsAt is { } now ? Music.Entries.ElementAtOrDefault(now + 1)?.Song?.CoverId : null;

    // ---- Time ----

    /// <summary>Another device plays, or played last.</summary>
    public bool IsFollowing => Music.Output is not null;

    public double Position => _scrub ?? Music.PositionMs / 1000.0;
    public double Duration => Music.DurationMs / 1000.0;
    public string Elapsed => Formatting.SongPlace((long)(Position * 1000));
    public string Length => Formatting.SongLength(Music.DurationMs);

    /// <summary>A queue that ran to its end has no song to seek in.</summary>
    public bool CanSeek => Music.CanGoBack;

    /// <summary>While the seek line is dragged: the shown time follows the pointer.</summary>
    public double? Scrub
    {
        get => _scrub;
        set
        {
            if (_scrub is null && value is not null) _scrubbedSong = Entry?.SongId;
            _scrub = value;
            Raise();
            Raise(nameof(Position));
            Raise(nameof(Elapsed));
        }
    }

    /// <summary>A drag that outlasted its song says nothing about the next one.</summary>
    public void Seek(double seconds)
    {
        var dragged = _scrubbedSong;
        _scrubbedSong = null;
        if (dragged is null || dragged == Entry?.SongId) Music.Press(new Press.Seek((ulong)Math.Max(0, seconds * 1000)));
    }

    /// <summary>What stands in the time's place while playback moves or its device is gone; else null.</summary>
    public string? TimeReplacement
    {
        get
        {
            if (Music.MovingTo is { } pending)
            {
                if (pending == Music.OwnDevice) return "Starting on this PC…";
                return $"Moving to {Music.Live?.Devices.FirstOrDefault(device => device.Id == pending)?.Name ?? "the other device"}…";
            }
            // Why it is paused, until another device plays.
            if (Music.Live?.Lost is { } lost)
            {
                var name = lost.DeviceName.Length > 0 ? lost.DeviceName : "The other device";
                return $"{name} {(lost.Online ? "lost connection" : "is offline")} · stopped at {Elapsed}";
            }
            return Music.Output is { Online: false } output ? $"{output.Name} is offline" : null;
        }
    }

    public bool ShowsTime => TimeReplacement is null;
    public bool ShowsTimeReplacement => TimeReplacement is not null;

    // ---- Transport ----

    public bool ShowsPause => Music.Plays;
    public bool CanPlay => HasEntry;
    public string PlayGlyph => ShowsPause ? Glyph.Pause : Glyph.Play;
    public string PlayTip => ShowsPause ? "Pause" : "Play";
    public bool IsRunning => Music.Runs;

    public RelayCommand TogglePlay { get; }
    public RelayCommand Next { get; }
    public RelayCommand Previous { get; }

    // ---- The DJ ----

    public bool IsStation => Music.IsDj;

    /// <summary>The running DJ's name: the DJ button shows it.</summary>
    public string? StationName => Music.StationName(Music.Queue?.Station);

    public RelayCommand SkipAlbum { get; }
    public RelayCommand Dislike { get; }

    public string DislikeTip => StationName is { } name ? $"Dislike: skip this album and never play it on {name}" : "Dislike";

    private void DislikeAlbum()
    {
        if (Music.Queue?.Station is not { } station || Entry is not { AlbumId: { } album } now) return;
        _disliking = new Disliked(station, StationName ?? "this DJ", album, now.AlbumName);
        PressSkip(new Press.Dislike(album));
    }

    private bool CanSkip => IsStation && !_skip.IsOn;

    private void PressSkip(Press press)
    {
        if (Music.Queue is not { } queue) return;
        _skip.Start(queue);
        var presses = ++_skips;
        RaiseSkip();
        // A press that never gets an answer must not wait for ever.
        DispatcherTimer.RunOnce(() =>
        {
            if (_skips == presses) EndSkip();
        }, SkipWait.Longest);
        Music.Press(press);
    }

    private void EndSkip()
    {
        _skip.End();
        RaiseSkip();
    }

    private void RaiseSkip()
    {
        SkipAlbum.RaiseCanExecuteChanged();
        Dislike.RaiseCanExecuteChanged();
    }

    private async Task UndoAsync()
    {
        if (_toast is not { } toast || _undone) return;
        try
        {
            await _services.Core.UndoDislike(toast.StationId, toast.AlbumId);
            ShowToast(toast, undone: true);
        }
        catch (ReadException error)
        {
            Say(Words.Of(error));
        }
    }

    // ---- Output ----

    public string OutputTip => Music.Output is { } output
        ? $"Play on: {output.Name}, {(output.Online ? ShowsPause ? "playing" : "paused" : "offline")}"
        : "Play on: This PC";

    public string FollowedName => Music.Output?.Name ?? "";
    public string FollowedGlyph => Music.Output is { } output ? DeviceGlyphs.For(output.Kind) : Glyph.Desktop;
    public bool FollowedPlaying => Music.Output is { Online: true } && ShowsPause;
    public bool FollowedOffline => Music.Output is { Online: false };
    /// <summary>The music has arrived on another device, or came from there last: that device stands in the volume's place, as
    /// the volume is this PC's. While the music moves, all stays as it was.</summary>
    public bool IsElsewhere { get; private set; }
    public bool HasVolume => !IsElsewhere;

    public string ThisDeviceGlyph => DeviceGlyphs.For(ThisComputer.Kind);
    public string SpeakerGlyph => Music.Muted ? Glyph.Mute : Glyph.Volume3;
    public string MuteTip => Music.Muted ? "Unmute" : "Mute";

    public void Transfer(string deviceId) => Music.Transfer(deviceId);

    /// <summary>This computer's own, in percent.</summary>
    public double Volume
    {
        get => Music.Volume * 100;
        set => SetVolume(value / 100, false);
    }

    public RelayCommand ToggleMute { get; }

    /// <summary>Volume Up / Down (Ctrl+Up / Ctrl+Down): 10 % steps, and it is heard again.</summary>
    public void StepVolume(double step) =>
        SetVolume((Music.Muted ? 0 : Music.Volume) + step, false);

    /// <summary>Not while the music is elsewhere: this computer's volume would change unseen and unheard.</summary>
    private void SetVolume(double volume, bool muted)
    {
        if (HasVolume) _services.Core.Volume(Math.Clamp(volume, 0, 1), muted);
    }

    // ---- What an action says back, above the player bar ----

    /// <summary>What went wrong, for 4 s.</summary>
    public string? Pill
    {
        get => _pill;
        private set => Set(ref _pill, value);
    }

    /// <summary>What did not happen, when <see cref="Pill"/> is the reason.</summary>
    public string PillTitle { get; private set; } = "";

    public void Say(string text, string title = "")
    {
        var pill = ++_pills;
        PillTitle = title;
        Pill = null;
        Pill = text;
        Raise(nameof(HasToast));
        DispatcherTimer.RunOnce(() =>
        {
            if (_pills != pill) return;
            Pill = null;
            Raise(nameof(HasToast));
        }, PillTime);
    }

    public bool HasToast => _toast is not null && _pill is null;

    public string ToastText => _toast is not { } toast ? ""
        : _undone ? $"“{toast.AlbumName}” may play on {toast.StationName} again"
        : $"“{toast.AlbumName}” will not play on {toast.StationName} again";

    /// <summary>Empty once it is undone.</summary>
    public string ToastAction => _undone ? "" : "Undo";

    public RelayCommand UndoDislike { get; }

    private void ShowToast(Disliked disliked, bool undone)
    {
        var toast = ++_toasts;
        (_toast, _undone) = (disliked, undone);
        RaiseToast();
        DispatcherTimer.RunOnce(() =>
        {
            if (_toasts != toast) return;
            _toast = null;
            RaiseToast();
        }, undone ? PillTime : ToastTime);
    }

    private void RaiseToast()
    {
        foreach (var name in new[] { nameof(HasToast), nameof(ToastText), nameof(ToastAction) }) Raise(name);
    }

    // ---- Updates ----

    private double _raisedDuration = -1;

    private void RaiseTime()
    {
        Raise(nameof(Position));
        Raise(nameof(Elapsed));
        // The length changes with the song only; the media card takes a change for a reason to write itself again.
        if (Duration == _raisedDuration) return;
        _raisedDuration = Duration;
        Raise(nameof(Duration));
        Raise(nameof(Length));
    }

    private void RaiseVolume()
    {
        foreach (var name in new[] { nameof(Volume), nameof(SpeakerGlyph), nameof(MuteTip) }) Raise(name);
    }

    private void Refresh()
    {
        if (Music.MovingTo is null) IsElsewhere = IsFollowing;
        _skip.Follow(Music.Queue);
        foreach (var name in RefreshedNames) Raise(name);
        RaiseTime();
        foreach (var command in new[] { TogglePlay, Next, Previous, SkipAlbum, Dislike }) command.RaiseCanExecuteChanged();
        _clock.IsEnabled = !_stopped && HasEntry && IsRunning;
    }

    /// <summary>The sign-in has ended, and no update will say that the music has. The clock would keep the window alive.</summary>
    public void Stop()
    {
        _stopped = true;
        _clock.Stop();
    }

    private static readonly string[] RefreshedNames =
    [
        nameof(Entry), nameof(HasEntry), nameof(Title), nameof(Artist),
        nameof(AlbumName), nameof(AlbumId), nameof(CoverId), nameof(ArtistId), nameof(IsFollowing),
        nameof(TimeReplacement), nameof(ShowsTime), nameof(ShowsTimeReplacement),
        nameof(ShowsPause), nameof(CanPlay), nameof(CanSeek), nameof(PlayGlyph), nameof(PlayTip), nameof(IsRunning), nameof(IsStation), nameof(StationName),
        nameof(DislikeTip), nameof(OutputTip), nameof(FollowedName), nameof(FollowedGlyph),
        nameof(FollowedPlaying), nameof(FollowedOffline), nameof(IsElsewhere), nameof(HasVolume),
    ];
}
