using System.ComponentModel;
using System.Diagnostics;
using Segno.WinUI.Threading;
using Segno.WinUI.ViewModels;
using Segno.Core;
using Segno.Client;
using Windows.Media;
using Windows.Media.Playback;
using Windows.Storage.Streams;

namespace Segno.WinUI.Services;

/// <summary>
/// Windows' System Media Transport Controls: the media keys, the media card of the volume flyout
/// and the lock screen. The Mac's MPNowPlayingInfoCenter and MPRemoteCommandCenter in one.
/// </summary>
/// <remarks>
/// <para>The controls come from a <see cref="MediaPlayer"/> that never plays (the app plays through libmpv) with its
/// command manager off, Microsoft's way for an app that drives the controls itself. Unlike
/// <c>ISystemMediaTransportControlsInterop.GetForWindow</c> it needs no window handle and no hand-written COM vtable,
/// and it keeps working while the window is minimised or already hidden for quitting.</para>
/// <para>The card shows the live queue's song wherever it plays, with that device's play state, and its buttons act
/// where the music plays; after the end of the queue Play starts it again on this computer. Windows has no toggle command: the keyboard's Play/Pause key and the card's button arrive as
/// Play or Pause by the state shown.</para>
/// </remarks>
public sealed class SystemMediaControls : IDisposable
{
    private static readonly TimeSpan TimelineInterval = TimeSpan.FromSeconds(5);

    private readonly AppServices _services;
    private readonly PlaybackViewModel _playback;
    private readonly MediaPlayer _carrier;
    private readonly SystemMediaTransportControls _controls;
    private CardSong? _shown;
    private string? _thumbnailCover;
    private MediaPlaybackStatus? _status;
    private long _timelineAt;
    private InMemoryRandomAccessStream? _thumbnail;
    private double _timelinePosition;
    private double _timelineDuration = -1;
    private bool _disposed;

    private SystemMediaControls(AppServices services, PlaybackViewModel playback, MediaPlayer carrier)
    {
        _services = services;
        _playback = playback;
        _carrier = carrier;
        _carrier.CommandManager.IsEnabled = false;
        _controls = _carrier.SystemMediaTransportControls;
        _controls.IsEnabled = true;
        _controls.IsStopEnabled = false;
        _controls.ButtonPressed += OnButtonPressed;
        _controls.PlaybackPositionChangeRequested += OnPositionRequested;
        playback.PropertyChanged += OnPlaybackChanged;
        Update();
    }

    /// <summary>
    /// The controls, or null where Windows has no media stack (an N edition without the Media Feature Pack): the app
    /// then plays without the media keys and the card.
    /// </summary>
    public static SystemMediaControls? TryCreate(AppServices services, PlaybackViewModel playback)
    {
        MediaPlayer? carrier = null;
        try
        {
            carrier = new MediaPlayer();
            return new SystemMediaControls(services, playback, carrier);
        }
        catch (Exception error)
        {
            carrier?.Dispose();
            Log.Failed("media keys", error);
            return null;
        }
    }

    private void OnButtonPressed(SystemMediaTransportControls sender, SystemMediaTransportControlsButtonPressedEventArgs e) =>
        Dispatcher.UIThread.Post(() => Pressed(e.Button));

    private void OnPositionRequested(SystemMediaTransportControls sender, PlaybackPositionChangeRequestedEventArgs e) =>
        Dispatcher.UIThread.Post(() => Seek(e.RequestedPlaybackPosition.TotalSeconds));

    private void Pressed(SystemMediaTransportControlsButton button)
    {
        if (_disposed) return;
        Log.Note($"media key: {button}");
        switch (button)
        {
            case SystemMediaTransportControlsButton.Play:
                // Windows sends this for Play/Pause too. After the end of the queue nobody has a pause to go on from, so
                // the music starts where the key is.
                if (_playback.CanPlay)
                    _services.Music.Press(_services.Music is { Queue.Finished: true, Plays: false } ? new Press.PlayHere() : new Press.Play());
                break;
            case SystemMediaTransportControlsButton.Pause:
                // Windows sends it only while its card shows music as playing. When that has just ended, a start may still
                // be on its way to this computer.
                _services.Music.Press(_services.Music.Plays ? new Press.Pause() : new Press.PauseHere());
                break;
            case SystemMediaTransportControlsButton.Next:
                _services.Music.Press(new Press.Next());
                break;
            case SystemMediaTransportControlsButton.Previous:
                _services.Music.Press(new Press.Previous());
                break;
        }
    }

    private void Seek(double seconds)
    {
        if (_disposed || !_playback.CanSeek) return;
        _playback.Seek(seconds);
    }

    private void OnPlaybackChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (_disposed) return;
        if (e.PropertyName == nameof(PlaybackViewModel.Position))
        {
            UpdateTimelineIfDue();
            return;
        }
        if (e.PropertyName is nameof(PlaybackViewModel.Entry) or nameof(PlaybackViewModel.ShowsPause)
            or nameof(PlaybackViewModel.CanPlay) or nameof(PlaybackViewModel.CanSeek) or nameof(PlaybackViewModel.Duration))
            Update();
    }

    private void Update()
    {
        var entry = _playback.Entry;
        _controls.IsPlayEnabled = _playback.CanPlay;
        _controls.IsPauseEnabled = _playback.ShowsPause;
        _controls.IsNextEnabled = _playback.Next.CanExecute(null);
        _controls.IsPreviousEnabled = _playback.Previous.CanExecute(null);
        var status = entry is null ? MediaPlaybackStatus.Closed
            : _playback.ShowsPause ? MediaPlaybackStatus.Playing
            : MediaPlaybackStatus.Paused;
        var changed = status != _status || _playback.Duration != _timelineDuration;
        if (status != _status)
        {
            _status = status;
            _controls.PlaybackStatus = status;
        }
        UpdateDisplay();
        if (changed) UpdateTimeline();
        else UpdateTimelineIfDue();
    }

    /// Title, artist, album and the cover: from the cover cache, 472 pixels wide, as a PNG stream (the token never
    /// goes into a URL, and Windows' WebP decoder is not on every machine).
    private void UpdateDisplay()
    {
        var shown = _playback.Entry is null ? null
            : new CardSong(_playback.Title, _playback.Artist, _playback.AlbumName, _playback.CoverId);
        if (shown == _shown) return;
        _shown = shown;
        var display = _controls.DisplayUpdater;
        if (shown is not { } song)
        {
            display.ClearAll();
            display.Update();
            _thumbnailCover = null;
            DropThumbnail();
            return;
        }
        display.Type = MediaPlaybackType.Music;
        display.MusicProperties.Title = song.Title;
        display.MusicProperties.Artist = song.Artist;
        display.MusicProperties.AlbumTitle = song.Album;
        if (song.Cover != _thumbnailCover)
        {
            _thumbnailCover = song.Cover;
            display.Thumbnail = null;
            DropThumbnail();
            if (song.Cover is { } cover) _ = LoadThumbnailAsync(cover);
        }
        display.Update();
    }

    private async Task LoadThumbnailAsync(string coverId)
    {
        var covers = _services.Covers;
        try
        {
            var bitmap = covers.TryGet(coverId, 472) ?? await covers.LoadAsync(coverId, 472);
            if (bitmap is null || _disposed || _thumbnailCover != coverId) return;
            var png = await bitmap.ToPngAsync();
            // A WinRT stream: the shell reads the cover from another process, which a wrapped .NET stream does not allow.
            var stream = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(stream))
            {
                writer.WriteBytes(png);
                await writer.StoreAsync();
                writer.DetachStream();
            }
            stream.Seek(0);
            if (_disposed || _thumbnailCover != coverId)
            {
                stream.Dispose();
                return;
            }
            _controls.DisplayUpdater.Thumbnail = RandomAccessStreamReference.CreateFromStream(stream);
            _controls.DisplayUpdater.Update();
            DropThumbnail();
            _thumbnail = stream;
        }
        catch (Exception error) when (error is not OperationCanceledException)
        {
            // No cover on the card: the song still shows.
            Log.Failed("media card cover", error);
        }
    }

    private void UpdateTimelineIfDue()
    {
        var since = Stopwatch.GetElapsedTime(_timelineAt);
        var expected = _timelinePosition + (_playback.IsRunning ? since.TotalSeconds : 0);
        if (since >= TimelineInterval || Math.Abs(_playback.Position - expected) > 1.5)
            UpdateTimeline();
    }

    private void UpdateTimeline()
    {
        _timelineAt = Stopwatch.GetTimestamp();
        _timelinePosition = _playback.Position;
        _timelineDuration = _playback.Duration;
        var duration = TimeSpan.FromSeconds(Math.Max(0, _playback.Duration));
        _controls.UpdateTimelineProperties(new SystemMediaTransportControlsTimelineProperties
        {
            StartTime = TimeSpan.Zero,
            MinSeekTime = TimeSpan.Zero,
            EndTime = duration,
            MaxSeekTime = duration,
            Position = TimeSpan.FromSeconds(Math.Clamp(_playback.Position, 0, Math.Max(0, _playback.Duration))),
        });
    }

    /// The cover stream the card showed until now (an InMemoryRandomAccessStream holds the PNG natively).
    private void DropThumbnail()
    {
        _thumbnail?.Dispose();
        _thumbnail = null;
    }

    private sealed record CardSong(string Title, string Artist, string Album, string? Cover);

    /// Quitting: the card goes with the app.
    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        _playback.PropertyChanged -= OnPlaybackChanged;
        // Windows keeps the controls after the player is gone, and with a handler left on them this whole sign-in.
        _controls.ButtonPressed -= OnButtonPressed;
        _controls.PlaybackPositionChangeRequested -= OnPositionRequested;
        _controls.DisplayUpdater.ClearAll();
        _controls.DisplayUpdater.Update();
        _controls.IsEnabled = false;
        DropThumbnail();
        _carrier.Dispose();
    }
}
