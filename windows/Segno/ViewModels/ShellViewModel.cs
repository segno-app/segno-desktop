using Segno.Core;
using Segno.Client;
using Segno.WinUI.Imaging;
using Segno.WinUI.Threading;
using Segno.WinUI.Navigation;
using Section = Segno.WinUI.Navigation.Section;
using Segno.WinUI.Pages;
using Segno.WinUI.Services;
using Segno.WinUI.Themes;

namespace Segno.WinUI.ViewModels;

/// <summary>
/// The window's state: navigation, the shell's visible parts, the album theme and every command.
/// </summary>
public sealed class ShellViewModel : ViewModelBase
{
    private readonly AppServices _services;
    private PageViewModel? _colouredPage;
    private const string QueueKey = "queue-column";
    private bool _queueVisible = QueueColumnState.IsVisible(LocalSettings.Get(QueueKey));
    private bool _isConnected = true;
    private bool _nowPlaying;
    private bool _showNowPlayingWhenIdle = LocalSettings.Get(IdleNowPlayingKey) != "off";

    /// <summary>Enter or Space was the last thing pressed, not the mouse: a page it opens takes the keyboard.</summary>
    public bool OpensByKey { get; set; }

    public ShellViewModel(AppServices services)
    {
        _services = services;
        services.Shell = this;
        Navigator = new Navigator();
        Navigator.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(Navigator.Current)) { ShowColour(); WatchLoading(); }
            if (e.PropertyName is nameof(Navigator.CanGoBack)) { Raise(nameof(CanGoBack)); GoBack!.RaiseCanExecuteChanged(); }
            if (e.PropertyName is nameof(Navigator.CanGoForward)) GoForward!.RaiseCanExecuteChanged();
        };

        GoBack = new RelayCommand(() =>
        {
            if (NowPlaying) NowPlaying = false;
            else Navigator.GoBack();
        }, () => IsConnected && (NowPlaying || Navigator.CanGoBack));
        GoForward = new RelayCommand(Navigator.GoForward, () => IsConnected && Navigator.CanGoForward);
        ShowHome = new RelayCommand(() => ShowSection(Section.Home), () => IsConnected);
        ShowArtists = new RelayCommand(() => ShowSection(Section.Artists), () => IsConnected);
        ShowAlbums = new RelayCommand(() => ShowSection(Section.Albums), () => IsConnected);
        ToggleQueue = new RelayCommand(() =>
        {
            // From Now Playing, which covers it, always to the queue.
            var show = !ShowQueueColumn;
            NowPlaying = false;
            QueueVisible = show;
        }, () => IsConnected);
        Retry = new RelayCommand(services.Core.Connect);

        ToggleNowPlaying = new RelayCommand(() => NowPlaying = !NowPlaying, () => IsConnected);
        ToggleMiniPlayer = new RelayCommand(() => MiniPlayer = !MiniPlayer);
        Playback = new PlaybackViewModel(services);
        Playback.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(PlaybackViewModel.HasEntry) && !Playback.HasEntry) NowPlaying = false;
        };

        PlayPause = new RelayCommand(() => Run(Playback.TogglePlay));
        PreviousSong = new RelayCommand(() => Run(Playback.Previous));
        NextSong = new RelayCommand(() => Run(Playback.Next));
        PreviousAlbum = new RelayCommand(() => SwitchAlbum(next: false));
        NextAlbum = new RelayCommand(() => SwitchAlbum(next: true));
        SkipAlbum = new RelayCommand(() => Run(Playback.SkipAlbum));
        GoToCurrentSong = new RelayCommand(() =>
        {
            NowPlaying = false;
            QueueVisible = true;
            Queue!.CentreCurrent();
        });
        VolumeUp = new RelayCommand(() => Playback.StepVolume(0.1));
        VolumeDown = new RelayCommand(() => Playback.StepVolume(-0.1));
        Mute = new RelayCommand(() => Run(Playback.ToggleMute));
        SaveQueueAsPlaylist = new RelayCommand(() => SaveQueueRequested?.Invoke(), () => IsConnected);
        NewQueue = new RelayCommand(() => services.Music.Press(new Press.New()));
        Refresh = new RelayCommand(() => Navigator.Current?.Reload(), () => IsConnected);
        Rate = new RelayCommand(p => RateCurrentAlbum(p));

        Queue = new QueueColumnViewModel(services);
        NowPlayingModel = new NowPlayingViewModel(services, Playback);
        Offline = new CantConnectViewModel();
        services.Music.ConnectionChanged += OnConnectionChanged;
        services.Music.VersionsChanged += OnVersionsChanged;
        services.Music.ColourChanged += colour => _ = Colour.TakeAsync(colour, services.Covers);
        services.Music.ReadAgain += ReadAgain;
    }

    /// <summary>Something in the library changed (REQ-BRW-10).</summary>
    public void ReadAgain()
    {
        (Navigator.Current as LibraryPage)?.Outdated();
        OutdateOthers();
    }

    /// <summary>A playlist was deleted: neither Back nor Forward leads to its page.</summary>
    public void LeavePlaylist(string id)
    {
        Navigator.Remove(page => page is PlaylistPageViewModel playlist && playlist.PlaylistId == id);
        ReadAgain();
    }

    /// <summary>The pages that are not on screen read again when they are shown.</summary>
    private void OutdateOthers()
    {
        foreach (var page in Navigator.Others.Concat(_sectionRoots.Values).Where(page => page != Navigator.Current).OfType<LibraryPage>())
            page.Outdated();
    }

    private static void Run(RelayCommand command)
    {
        if (command.CanExecute(null)) command.Execute(null);
    }

    /// <summary>The first connection shows Home; a later one reads the page on screen again. While the core connects or
    /// tries again the library stays.</summary>
    private void OnConnectionChanged()
    {
        Raise(nameof(IsReconnecting));
        switch (_services.Music.Connection)
        {
            case Connection.Online:
                IsConnected = true;
                if (Navigator.Current is null) ShowSection(Section.Home);
                else Navigator.Current.Reconnected();
                OutdateOthers();
                break;
            case Connection.NoAnswer or Connection.ServerError or Connection.WrongVersion:
                Offline.Reason = Words.Unreachable(_services.Music.Connection, _services.Music.Versions);
                IsConnected = false;
                break;
        }
        Raise(nameof(IsTooOld));
    }

    private void OnVersionsChanged()
    {
        Raise(nameof(TooOld));
        Raise(nameof(IsTooOld));
        if (_services.Music.Connection == Connection.WrongVersion)
            Offline.Reason = Words.Unreachable(Connection.WrongVersion, _services.Music.Versions);
    }

    /// <summary>The section root pages, made on the first switch to them and kept: a switch shows the same page again.</summary>
    private readonly Dictionary<Section, PageViewModel> _sectionRoots = new();

    private PageViewModel CreateSectionPage(Section section) => section switch
    {
        Section.Home => new HomePageViewModel(_services) { LitSection = Section.Home, IsSectionRoot = true },
        Section.Artists => new ArtistsPageViewModel(_services) { LitSection = Section.Artists, IsSectionRoot = true },
        _ => new AlbumsPageViewModel(_services) { LitSection = Section.Albums, IsSectionRoot = true },
    };

    /// <summary>
    /// One colour per window: the core says which, from what the page in front has to say about it. Now Playing
    /// and pages without a colour of their own take the playing album's.
    /// </summary>
    private void ShowColour()
    {
        if (_colouredPage != Navigator.Current)
        {
            if (_colouredPage is not null) _colouredPage.ShowingChanged -= ShowColour;
            _colouredPage = Navigator.Current;
            if (_colouredPage is not null) _colouredPage.ShowingChanged += ShowColour;
        }
        _services.Core.Showing(!_nowPlaying && _colouredPage is { } page ? page.Showing : new Showing.Playing());
    }

    private LibraryPage? _loadingPage;
    private DispatcherTimer? _loadingTimer;
    private bool _showLoading;

    /// <summary>A ring in the page column, only after 0.5 s and only while the page has nothing to draw.</summary>
    public bool ShowLoading { get => _showLoading; private set => Set(ref _showLoading, value); }

    private void WatchLoading()
    {
        if (_loadingPage is not null) _loadingPage.PropertyChanged -= OnLoadingChanged;
        _loadingPage = Navigator.Current as LibraryPage;
        if (_loadingPage is not null) _loadingPage.PropertyChanged += OnLoadingChanged;
        OnLoadingChanged(null, new System.ComponentModel.PropertyChangedEventArgs(nameof(LibraryPage.IsLoadingFirst)));
    }

    private void OnLoadingChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName != nameof(LibraryPage.IsLoadingFirst)) return;
        _loadingTimer?.Stop();
        ShowLoading = false;
        if (_loadingPage is not { IsLoadingFirst: true, HasPlaceholders: false }) return;
        _loadingTimer = new DispatcherTimer(TimeSpan.FromMilliseconds(500), (_, _) =>
        {
            _loadingTimer?.Stop();
            ShowLoading = _loadingPage is { IsLoadingFirst: true };
        });
        _loadingTimer.Start();
    }

    /// <summary>What is typed in the title bar's search box: the results page for the words, the one shown
    /// already when it is current. Without words the results go away and the page before them is back.</summary>
    public SearchPageViewModel? ShowResults(string text)
    {
        if (text.Trim().Length == 0)
        {
            if (!NowPlaying && Navigator.Current is SearchPageViewModel) Navigator.GoBack();
            return null;
        }
        NowPlaying = false;
        if (Navigator.Current is SearchPageViewModel shown)
        {
            shown.Query = text;
            return shown;
        }
        var page = new SearchPageViewModel(_services, text);
        Navigator.Push(page, inheritSection: false);
        return page;
    }

    public Navigator Navigator { get; }

    /// <summary>The "Can't Connect to Server" page shown in the page column while <see cref="IsOffline"/>.</summary>
    public CantConnectViewModel Offline { get; }

    /// <summary>Save queue as playlist (Ctrl+S): the window shows the dialog.</summary>
    public event Action? SaveQueueRequested;

    // ---- Navigation ----
    public RelayCommand GoBack { get; }
    public RelayCommand GoForward { get; }
    public RelayCommand ShowHome { get; }
    public RelayCommand ShowArtists { get; }
    public RelayCommand ShowAlbums { get; }
    public bool CanGoBack => Navigator.CanGoBack;

    /// <summary>Shows a section's root page; the one already shown stays.</summary>
    public void ShowSection(Section section)
    {
        NowPlaying = false;
        if (Navigator.Current is { IsSectionRoot: true } shown && shown.LitSection == section) return;
        if (_sectionRoots.TryGetValue(section, out var root))
        {
            // As a new page would: from the top, with the library read again (what is shown stays until then).
            root.ScrollOffset = 0;
            root.Reload();
        }
        else
        {
            root = _sectionRoots[section] = CreateSectionPage(section);
        }
        Navigator.Push(root, inheritSection: false);
    }

    // ---- Shell parts ----
    public bool QueueVisible
    {
        get => _queueVisible;
        set
        {
            if (!Set(ref _queueVisible, value)) return;
            Raise(nameof(ShowQueueColumn));
            // Kept across restarts; open when nothing is saved yet.
            LocalSettings.Set(QueueKey, QueueColumnState.Save(value));
        }
    }

    /// <summary>The queue column shows only when the person wants it and there is a connection.</summary>
    public bool ShowQueueColumn => _queueVisible && _isConnected && !_nowPlaying;

    public bool IsConnected
    {
        get => _isConnected;
        set
        {
            if (!Set(ref _isConnected, value)) return;
            Raise(nameof(ShowQueueColumn));
            Raise(nameof(IsOffline));
            foreach (var c in new[] { GoBack, GoForward, ShowHome, ShowArtists, ShowAlbums, ToggleQueue, ToggleNowPlaying, SaveQueueAsPlaylist })
                c.RaiseCanExecuteChanged();
        }
    }

    public bool IsOffline => !_isConnected;

    /// <summary>The library stays on screen meanwhile (REQ-SES-07).</summary>
    public bool IsReconnecting => _services.Music.Connection == Connection.Reconnecting;

    /// <summary>Says that the app or Segno needs an update (REQ-SES-09); null when they fit.</summary>
    public string? TooOld => Words.Of(_services.Music.Versions);

    /// <summary>For the line over the page, only while connected: a lost connection stands in the same place and comes first, and
    /// without the library the page that says so has the message.</summary>
    public bool IsTooOld => TooOld is not null && _services.Music.Connection == Connection.Online;

    /// <summary>Now Playing covers the page column and the queue column; the window takes the playing album's accent.</summary>
    public bool NowPlaying
    {
        get => _nowPlaying;
        set
        {
            if (value && !Playback.HasEntry) value = false;
            if (!Set(ref _nowPlaying, value)) return;
            Raise(nameof(ShowQueueColumn));
            GoBack.RaiseCanExecuteChanged();
            ShowColour();
        }
    }

    /// <summary>The pages, Now Playing and the commands read it.</summary>
    public AppServices Services => _services;

    public PlaybackViewModel Playback { get; }

    /// <summary>The queue column's list.</summary>
    public QueueColumnViewModel Queue { get; }

    /// <summary>The Now Playing page shown over both columns.</summary>
    public NowPlayingViewModel NowPlayingModel { get; }

    private const string GroupsByTypeKey = "artist.groups";
    private bool _groupsByType = LocalSettings.Get(GroupsByTypeKey) != "off";

    /// <summary>Settings: an artist page has a heading for each type of release. Off, it is one list by year.</summary>
    public bool GroupsByType
    {
        get => _groupsByType;
        set
        {
            if (Set(ref _groupsByType, value)) LocalSettings.Set(GroupsByTypeKey, value ? "on" : "off");
        }
    }

    private const string IdleNowPlayingKey = "nowPlaying.whenIdle";

    /// <summary>Settings: Now Playing opens after a minute without input while music plays.</summary>
    public bool ShowNowPlayingWhenIdle
    {
        get => _showNowPlayingWhenIdle;
        set
        {
            if (Set(ref _showNowPlayingWhenIdle, value)) LocalSettings.Set(IdleNowPlayingKey, value ? "on" : "off");
        }
    }

    private const string KeepPlayingKey = "keepPlaying.whenClosed";

    /// <summary>Settings: closing the window while music plays here only minimises it.</summary>
    public bool KeepPlayingWhenClosed
    {
        get => LocalSettings.Get(KeepPlayingKey) != "off";
        set
        {
            LocalSettings.Set(KeepPlayingKey, value ? "on" : "off");
            Raise();
        }
    }

    /// <summary>Settings → Sign out…: the window drops the stored token and starts at the sign-in.</summary>
    public event Action? SignOutRequested;

    public void SignOut() => SignOutRequested?.Invoke();

    /// <summary>What colours the window and its backdrop.</summary>
    public WindowColour Colour { get; } = new();

    // ---- Commands ----
    public RelayCommand ToggleQueue { get; }
    public RelayCommand Retry { get; }
    public RelayCommand ToggleNowPlaying { get; }

    /// <summary>The window as the mini player: a compact overlay, always on top.</summary>
    public bool MiniPlayer { get => _miniPlayer; set => Set(ref _miniPlayer, value); }

    private bool _miniPlayer;

    /// <summary>Ctrl+Shift+M, the bar's ⤢ menu, the jump list.</summary>
    public RelayCommand ToggleMiniPlayer { get; }
    public RelayCommand PlayPause { get; }
    public RelayCommand PreviousSong { get; }
    public RelayCommand NextSong { get; }
    public RelayCommand PreviousAlbum { get; }
    public RelayCommand NextAlbum { get; }
    public RelayCommand SkipAlbum { get; }
    public RelayCommand GoToCurrentSong { get; }
    public RelayCommand VolumeUp { get; }
    public RelayCommand VolumeDown { get; }
    public RelayCommand Mute { get; }
    public RelayCommand SaveQueueAsPlaylist { get; }
    public RelayCommand NewQueue { get; }
    public RelayCommand Refresh { get; }
    public RelayCommand Rate { get; }

    /// <summary>
    /// Previous / Next Album on an album page: the artist's neighbouring album takes the page's place (Back still leads
    /// to where the album was opened from), as the Mac's Library menu does.
    /// </summary>
    private void SwitchAlbum(bool next)
    {
        if (NowPlaying || Navigator.Current is not AlbumPageViewModel page) return;
        if ((next ? page.NextAlbum : page.PreviousAlbum) is { } album) Navigator.Replace(new AlbumPageViewModel(_services, album.Id, album.Name, album));
    }

    /// <summary>Keys 0–5: the playing album's rating (0 clears it), as Now Playing shows it.</summary>
    private void RateCurrentAlbum(object? parameter)
    {
        if (parameter is int rating) NowPlayingModel.Rating = rating;
    }
}
