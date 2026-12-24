using Segno.Core;
using Segno.Client;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Services;

/// <summary>The taskbar follows the music: the preview's buttons and the jump list's recently played albums.</summary>
internal sealed class TaskbarControls
{
    private readonly WindowsShell _windows;
    private readonly AppServices _services;
    private readonly PlaybackViewModel _playback;
    private string? _album;
    private bool _stopped;

    public TaskbarControls(WindowsShell windows, AppServices services, PlaybackViewModel playback)
    {
        (_windows, _services, _playback) = (windows, services, playback);
        _windows.ButtonPressed += Press;
    }

    public void Press(TaskbarButton button)
    {
        if (_stopped) return;
        var command = button switch
        {
            TaskbarButton.Previous => _playback.Previous,
            TaskbarButton.Next => _playback.Next,
            _ => _playback.TogglePlay,
        };
        if (command.CanExecute(null)) command.Execute(null);
    }

    /// <summary>A start with "Play / Pause": what is to play is known only a moment after connecting. After 10 s the
    /// command is dropped, since it would then act out of nowhere.</summary>
    public void PlayPauseWhenPossible()
    {
        var toggle = _playback.TogglePlay;
        var until = Environment.TickCount64 + 10_000;
        void TryNow(object? sender, EventArgs e)
        {
            var inTime = Environment.TickCount64 <= until;
            if (inTime && !toggle.CanExecute(null)) return;
            toggle.CanExecuteChanged -= TryNow;
            if (inTime) toggle.Execute(null);
        }
        toggle.CanExecuteChanged += TryNow;
        TryNow(null, EventArgs.Empty);
    }

    /// <summary>What plays, or whether it plays, has changed: the play button shows Play or Pause, and the jump list
    /// changes whenever another album starts.</summary>
    public void Follow()
    {
        _windows.ShowState(_playback.ShowsPause, _playback.HasEntry);
        if (_playback.AlbumId == _album && _shown || _services.Music.Connection != Connection.Online) return;
        _album = _playback.AlbumId;
        _shown = true;
        FirstFrame.Afterwards(() => _ = UpdateAsync());
    }

    /// <summary>Signed out: the jump list forgets the albums.</summary>
    public void Stop()
    {
        _stopped = true;
        WindowsShell.ClearJumpList();
    }

    private bool _shown;
    private bool _busy;
    private bool _again;

    /// <summary>One update at a time, on the UI thread (the shell's objects are apartment-threaded); a change while one
    /// runs is taken up after it.</summary>
    private async Task UpdateAsync()
    {
        if (_busy)
        {
            _again = true;
            return;
        }
        _busy = true;
        try
        {
            do
            {
                _again = false;
                var albums = await _services.Core.FirstAlbums(AlbumOrder.Played, 6);
                // Signed out meanwhile: the list was cleared and stays so.
                if (_stopped) return;
                WindowsShell.UpdateJumpList(albums.Select(album => (album.Id, album.Name)).ToList());
            }
            while (_again);
        }
        catch (ReadException error)
        {
            Log.Failed("jump list", error);
        }
        finally
        {
            _busy = false;
        }
    }
}
