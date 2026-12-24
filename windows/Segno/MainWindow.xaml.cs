using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using Segno.WinUI.Views;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace Segno.WinUI;

/// <summary>
/// The one window: the custom title bar (back, Segno, search) over the album's backdrop, and below it either the
/// sign-in or the library shell. Closing quits: the holder releases its lease first.
/// </summary>
public sealed partial class MainWindow : Window
{
    public const string WindowTitle = "Segno";
    /// <summary>
    /// The smallest main window, in effective pixels: the player bar keeps a usable seek bar beside its tools, and the
    /// title bar fits Now Playing's tools beside the signs of the sections. Smaller is the mini player's job.
    /// </summary>
    internal const int MinimumWidth = 900, MinimumHeight = 640;

    private AppServices? _services;
    private ShellViewModel? _shell;
    private IdleWatch? _idle;
    private TaskbarControls? _taskbar;
    private bool _closing;

    /// <param name="signedIn">A sign-in just made; null to take the stored one.</param>
    /// <param name="message">What the sign-in page says, or the notice after a sign-in just made.</param>
    public MainWindow((SignedIn Account, string Token)? signedIn = null, string? message = null)
    {
        StartupTiming.Mark("window xaml begun");
        // Before the views: they take the brushes it makes.
        Themes.HighContrast.Watch(AppWindow.Id);
        Themes.ThemeService.Apply(Themes.AlbumTheme.Brand);
        InitializeComponent();
        // The window-wide shortcuts live on Root: WinUI would otherwise show their keys as a tooltip wherever the
        // pointer rests (Ctrl+Shift+M everywhere).
        Root.KeyboardAcceleratorPlacementMode = Microsoft.UI.Xaml.Input.KeyboardAcceleratorPlacementMode.Hidden;
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);
        AppTitleBar.LayoutUpdated += (_, _) => FitCaptionInset();
        AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;
        Themes.CaptionButtons.Colour(AppWindow.TitleBar);
        Themes.HighContrast.Changed += ColourCaptionButtons;
        var minimum = KeepSmallest();
        AppWindow.Resize(new SizeInt32((int)(1280 * Scale), (int)(800 * Scale)));
        WindowPlacement.Restore(AppWindow, minimum);
        // It may have gone to a screen with another scaling.
        KeepSmallest();
        // After it took its place: maximising shows it, and would take a cover from before away.
        if (!FirstFrame.HasPassed) StartCurtain.Lower(WinRT.Interop.WindowNative.GetWindowHandle(this));
        AppWindow.Closing += OnClosing;
        AppWindow.SetIcon(System.IO.Path.Combine(AppContext.BaseDirectory, "Assets", "Segno.ico"));
        StartupTiming.Mark("window placed");
        _windowsShell = new WindowsShell(WinRT.Interop.WindowNative.GetWindowHandle(this));
        _windowsShell.CommandReceived += RunCommand;
        _windowsShell.ScaleChanged += () => KeepSmallest();
        _textSize.TextScaleFactorChanged += OnTextSizeChanged;
        // Both do nothing at the sign-in, where there are no services. The core has ended, or paused, before the message returns.
        _windowsShell.SessionEnding += () => _services?.End();
        _windowsShell.Suspending += () => _services?.Sleep();
        _windowsShell.Resumed += () => Threading.Dispatcher.UIThread.Post(() => _services?.Woke());

#if DEVELOPMENT
        TestPictures.Watch(Content);
#endif
        StartupTiming.Mark("window");
        if ((signedIn ?? SignInStore.Load()) is var (account, token))
        {
            Start(account, token);
            if (message is not null) _shell?.Playback.Say(message);
        }
        else ShowSignIn(message);
    }

    private readonly WindowsShell _windowsShell;

    private void ColourCaptionButtons() => Themes.CaptionButtons.Colour(AppWindow.TitleBar);

    private readonly Windows.UI.ViewManagement.UISettings _textSize = new();

    private void OnTextSizeChanged(Windows.UI.ViewManagement.UISettings sender, object e) =>
        Threading.Dispatcher.UIThread.Post(FitTitleBar);

    private double Scale => GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / 96.0;

    /// <summary>The presenter counts the smallest window in physical pixels, so it changes with the scaling.</summary>
    private SizeInt32 KeepSmallest()
    {
        var minimum = new SizeInt32((int)(MinimumWidth * Scale), (int)(MinimumHeight * Scale));
        if ((AppWindow.Presenter as OverlappedPresenter ?? _overlapped) is { } presenter)
        {
            presenter.PreferredMinimumWidth = minimum.Width;
            presenter.PreferredMinimumHeight = minimum.Height;
        }
        return minimum;
    }

    /// <summary>
    /// WinUI's TitleBar reserves the caption buttons' width in physical pixels as if they were effective pixels, so at
    /// 200 % a strip as wide as the buttons again stays empty between Settings and Minimize. The padding column gets
    /// the real width: the queue's buttons sit right by the window buttons.
    /// </summary>
    private void FitCaptionInset()
    {
        if (AppTitleBar.XamlRoot is not { } root) return;
        _rightPadding ??= FindColumn(AppTitleBar, "RightPaddingColumn");
        if (_rightPadding is null) return;
        // LayoutUpdated can still fire while the window closes, when AppWindow is already gone.
        if (AppWindow?.TitleBar is not { } bar) return;
        var width = bar.RightInset / root.RasterizationScale;
        // A minimised window reports an inset below zero, which GridLength refuses.
        if (width < 0) return;
        if (Math.Abs(_rightPadding.Width.Value - width) > 0.5) _rightPadding.Width = new GridLength(width);
    }

    private ColumnDefinition? _rightPadding;

    private static ColumnDefinition? FindColumn(DependencyObject parent, string name)
    {
        for (var i = 0; i < Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var child = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(parent, i);
            if (child is Grid grid && grid.FindName(name) is ColumnDefinition column && grid.ColumnDefinitions.Contains(column)) return column;
            if (FindColumn(child, name) is { } found) return found;
        }
        return null;
    }

    /// <summary>The window's title "Song — Segno" is the taskbar preview's caption.</summary>
    private void FollowPlayback(string? property = null)
    {
        if (property is not (null or nameof(PlaybackViewModel.Title) or nameof(PlaybackViewModel.HasEntry)
            or nameof(PlaybackViewModel.ShowsPause) or nameof(PlaybackViewModel.AlbumId))) return;
        if (_shell?.Playback is not { } playback) return;
        Title = playback.HasEntry && playback.Title.Length > 0 ? $"{playback.Title} — {WindowTitle}" : WindowTitle;
        _taskbar?.Follow();
    }

    /// <summary>A jump list command (WindowsShell): Play / Pause, Mini player, or play a recent album.</summary>
    private void RunCommand(string command)
    {
        // Quit also at the sign-in: the uninstaller sends it.
        if (command == WindowsShell.QuitArgument)
        {
            Quit();
            return;
        }
        if (_shell is not { } shell || _services is not { } services) return;
        if (command == WindowsShell.PlayPauseArgument) _taskbar?.Press(TaskbarButton.PlayPause);
        else if (command == WindowsShell.MiniPlayerArgument) shell.MiniPlayer = true;
        else if (command.StartsWith(WindowsShell.AlbumArgument) && shell.IsConnected)
            _ = services.Actions.PlayAsync(command[WindowsShell.AlbumArgument.Length..]);
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(nint window);

    private void ShowSignIn(string? message)
    {
        NavHost.Visibility = SearchBox.Visibility = TitleTools.Visibility = Visibility.Collapsed;
        BackButton.Visibility = Visibility.Collapsed;
        var (address, user) = SignInStore.Last;
        var page = new SignInView(Start, address, user, message);
        Host.Content = page;
        StartCurtain.PageIsReady("sign-in");
        if (message is null && AppPaths.TestSetting("SEGNO_APP_SIGN_IN") is { } test)
            page.SignInForTest(test, keep: AppPaths.TestSetting("SEGNO_APP_KEEP") is not null);
    }

    /// <summary>Signed in: the services start and the library shell replaces the sign-in.</summary>
    private void Start(SignedIn account, string token)
    {
        // A kept sign-in too: the setting may name other servers than when it was made.
        if (!AppPaths.MaySignIn(account.Address))
        {
            ShowSignIn(SignInView.TestServersOnly);
            return;
        }
        StartupTiming.Mark("signed in");
        _services = new AppServices(account, token);
        StartupTiming.Mark("services");
        _shell = new ShellViewModel(_services);
        BackdropHost.Content = new Views.WindowBackdrop(_shell.Colour);
        var view = new ShellView(_shell);
        view.EditSignInRequested += EditSignIn;
        _shell.SignOutRequested += SignOut;
        _notice = new NoticeBar(_shell.Playback);
        NoticeHost.Content = _notice.View;
        // Back and forward: the mouse's side buttons here, Alt+Left/Right and the Back keys in the shortcut table.
        Root.AddHandler(UIElement.PointerPressedEvent, new Microsoft.UI.Xaml.Input.PointerEventHandler(OnSideButton), true);
        Root.AddHandler(UIElement.PointerPressedEvent, new Microsoft.UI.Xaml.Input.PointerEventHandler(OnPressed), true);
        Root.PreviewKeyDown += (_, e) => _shell.OpensByKey = e.Key is Windows.System.VirtualKey.Enter or Windows.System.VirtualKey.Space;
        new Shortcuts(Root, _shell, OpenSearch, Quit).Listen();
        Root.SizeChanged += (_, _) => FitTitleBar();
        StartupTiming.Mark("views");
        Host.Content = view;
        _nav = new TitleNav(_shell);
        _djAndQueues = new DjAndQueues(_shell, DjButton, QueuesButton);
        _playOn = new DeviceButtons(_shell, NpPlayOnButton, FlyoutPlacementMode.Bottom, NpMuteButton, inTitleBar: true);
        QueueButton.Command = _shell.ToggleQueue;
        ShowQueueTools();
        // A DJ's or a device's name comes and goes.
        TitleTools.SizeChanged += (_, _) => FitTitleBar();
        NavHost.SizeChanged += (_, _) => FitTitleBar();
        BarContent.SizeChanged += (_, _) => FitTitleBar();
        var playback = _shell.Playback;
        void ShowSpeaker()
        {
            NpMuteGlyph.Glyph = playback.SpeakerGlyph;
            ToolTipService.SetToolTip(NpMuteButton, playback.MuteTip);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(NpMuteButton, playback.MuteTip);
            ToolTipService.SetToolTip(NpPlayOnButton, playback.OutputTip);
        }
        playback.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(PlaybackViewModel.SpeakerGlyph) or nameof(PlaybackViewModel.OutputTip)
                or nameof(PlaybackViewModel.MuteTip)) ShowSpeaker();
        };
        ShowSpeaker();
        NavHost.Content = _nav;
        FitTitleBar();
        NavHost.Visibility = SearchBox.Visibility = TitleTools.Visibility = Visibility.Visible;
        _shell.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(ShellViewModel.CanGoBack) or nameof(ShellViewModel.NowPlaying)) UpdateBack();
            if (e.PropertyName is nameof(ShellViewModel.NowPlaying))
            {
                ShowNowPlaying();
                ShowSearched();
            }
            if (e.PropertyName is nameof(ShellViewModel.MiniPlayer)) ShowMiniPlayer();
            if (e.PropertyName is nameof(ShellViewModel.ShowQueueColumn) or nameof(ShellViewModel.IsConnected)) ShowQueueTools();
        };
        _shell.Navigator.PropertyChanged += (_, _) =>
        {
            UpdateBack();
            ShowSearched();
        };
        _taskbar = new TaskbarControls(_windowsShell, _services, _shell.Playback);
        _shell.Playback.PropertyChanged += (_, e) => FollowPlayback(e.PropertyName);
        // Connected: the taskbar catches up, and a jump list command this start was given runs.
        var services = _services;
        var starting = true;
        services.Music.ConnectionChanged += () =>
        {
            if (services.Music.Connection == Connection.SignedOut) SignedOut();
            if (services.Music.Connection != Connection.Online) return;
            StartupTiming.Mark("connected");
            FollowPlayback();
            // Posted: the page and the player bar are laid out, and Can't Connect has gone.
            // At the start WinUI may have given the keyboard to the search box; nobody types there yet.
            var first = starting;
            starting = false;
            Threading.Dispatcher.UIThread.Post(() => view.FocusPlayer(evenFromText: first && FocusedSearch is { Text.Length: 0 }));
            if (App.StartCommand is { } command)
            {
                App.StartCommand = null;
                if (command == WindowsShell.PlayPauseArgument) _taskbar.PlayPauseWhenPossible();
                else RunCommand(command);
            }
        };
        if (App.StartCommand == WindowsShell.MiniPlayerArgument)
        {
            App.StartCommand = null;
            _shell.MiniPlayer = true;
        }
        ShowNowPlaying();
        UpdateBack();
        FollowPlayback();
        _idle = new IdleWatch(_shell, this, Root);
        StartupTiming.Mark("wired");
        // The media keys and card take a while to make and nothing on screen needs them.
        FirstFrame.Afterwards(() =>
        {
            if (_closing || !ReferenceEquals(_services, services)) return;
            services.MediaControls = SystemMediaControls.TryCreate(services, playback);
        });
        FirstFrame.Afterwards(() =>
        {
            if (_closing || !ReferenceEquals(_services, services)) return;
            services.Outputs = OutputWatch.TryCreate(() => services.Music.Press(new Press.PauseHere()));
        });
        FirstFrame.Afterwards(() => MakeCoveredViews(nowPlaying: true, mini: false));
        FirstFrame.Afterwards(() => MakeCoveredViews(nowPlaying: false, mini: true));
    }

    /// <summary>Settings → Sign out: this computer lets go of the music, Segno revokes the token, and a new window asks
    /// for a sign-in.</summary>
    private async void SignOut()
    {
        if (_closing) return;
        _closing = true;
        AppWindow.Hide();
        SignInStore.Clear();
        var host = _services?.Account.Host;
        var revoked = await LeaveSignInAsync(revoke: true);
        ((App)Application.Current).Replace(null, revoked ? null : NotRevoked(host));
    }

    private static string NotRevoked(string? host) =>
        $"Segno did not answer. This computer may still be signed in there: see the devices at {host}.";

    /// <summary>Segno does not know the token any more.</summary>
    private async void SignedOut()
    {
        if (_closing) return;
        _closing = true;
        SignInStore.Clear();
        await LeaveSignInAsync(revoke: false);
        ((App)Application.Current).Replace(null, "This computer was signed out at Segno. Sign in again.");
    }

    /// <summary>The present sign-in ends: the core stops and the taskbar forgets its albums. False: Segno did not
    /// confirm that the token is revoked.</summary>
    private async Task<bool> LeaveSignInAsync(bool revoke)
    {
        var revoked = true;
        if (_services is { } services)
        {
            _services = null;
            if (revoke) revoked = await services.SignOutAsync();
            else await services.EndAsync();
            _shell?.Playback.Stop();
            _shell?.Navigator.End();
            // Not every page is unloaded when its window closes, and it lets go of the app's brushes only then.
            Host.Content = null;
            _shell?.Colour.End();
            SongSelection.Clear();
            PageTransitions.BarCover = null;
            services.Forget();
        }
        _taskbar?.Stop();
        return revoked;
    }

    private bool _editingSignIn;

    /// <summary>Can't connect → "Edit sign-in…": the form over the library. The present sign-in stays until a new one
    /// succeeds; then a new window with its own services takes this one's place.</summary>
    private void EditSignIn()
    {
        var library = Host.Content;
        _editingSignIn = true;
        NavHost.Visibility = SearchBox.Visibility = TitleTools.Visibility = BackButton.Visibility = Visibility.Collapsed;
        Host.Content = new SignInView(SignInAgain, _services?.Account.Address, _services?.Account.UserName,
            cancelled: () =>
            {
                _editingSignIn = false;
                Host.Content = library;
                NavHost.Visibility = SearchBox.Visibility = TitleTools.Visibility = Visibility.Visible;
                UpdateBack();
            });
    }

    private async void SignInAgain(SignedIn account, string token)
    {
        if (_closing) return;
        _closing = true;
        if (_fullBounds is null) WindowPlacement.Save(AppWindow);
        Host.IsHitTestVisible = false;
        var host = _services?.Account.Host;
        var revoked = await LeaveSignInAsync(revoke: true);
        ((App)Application.Current).Replace((account, token), revoked ? null : NotRevoked(host));
    }

    /// <summary>Closes this window after another one took its place; its services are stopped already.</summary>
    public void Retire()
    {
        _idle?.Stop();
        _windowsShell.Dispose();
        _textSize.TextScaleFactorChanged -= OnTextSizeChanged;
        Themes.HighContrast.Changed -= ColourCaptionButtons;
        Close();
    }

    /// <summary>Which layer shows: the mini player over everything, else Now Playing under the title bar (which then
    /// shows no search), else the library. Covered layers leave the tab order and UI
    /// Automation.</summary>
    private NowPlayingView? _nowPlayingView;
    private MiniPlayerView? _miniPlayerView;

    /// <summary>Now Playing and the mini player, made when they first show or once the start is over: their first opening
    /// then takes no longer, and the start does not wait for them.</summary>
    private void MakeCoveredViews(bool nowPlaying, bool mini)
    {
        if (_shell is not { } shell || _closing) return;
        if (nowPlaying && _nowPlayingView is null) NowPlayingHost.Content = _nowPlayingView = new NowPlayingView(shell);
        if (mini && _miniPlayerView is null) MiniPlayerHost.Content = _miniPlayerView = new MiniPlayerView(shell);
    }

    private bool _nowPlayingOpen;
    private NoticeBar? _notice;

    /// <summary>The notice stands just above the player bar; over Now Playing at the foot on the right; in the mini player, which is
    /// full down there, under the caption.</summary>
    private void PlaceNotice(bool mini, bool nowPlaying)
    {
        if (_notice is not null) _notice.Short = mini;
        NoticeHost.VerticalAlignment = mini ? VerticalAlignment.Top : VerticalAlignment.Bottom;
        // Now Playing has its transport in the middle of the foot: there the notice stands at the right.
        NoticeHost.HorizontalAlignment = nowPlaying ? HorizontalAlignment.Right : HorizontalAlignment.Center;
        NoticeHost.Margin = mini ? new Thickness(8, 36, 8, 0) : new Thickness(24, 0, 24, nowPlaying ? 16 : 68);
    }

    private void ShowNowPlaying()
    {
        var mini = _shell?.MiniPlayer == true;
        var open = !mini && _shell?.NowPlaying == true;
        MakeCoveredViews(open, mini);
        // The bar's cover grows into Now Playing's and shrinks back; prepared while the source is still on screen.
        if (open && !_nowPlayingOpen)
            PageTransitions.FlyNowPlaying(PageTransitions.BarCover, () => _nowPlayingView?.CoverElement);
        else if (!open && _nowPlayingOpen && !mini)
            PageTransitions.FlyNowPlaying(_nowPlayingView?.CoverElement, () => PageTransitions.BarCover);
        var opening = open && !_nowPlayingOpen;
        var changed = open != _nowPlayingOpen || mini != _miniPlayerOpen;
        _miniPlayerOpen = mini;
        _nowPlayingOpen = open;
        PlaceNotice(mini, open);
        MiniPlayerHost.Visibility = mini ? Visibility.Visible : Visibility.Collapsed;
        AppTitleBar.Visibility = mini ? Visibility.Collapsed : Visibility.Visible;
        NowPlayingHost.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        if (opening)
        {
            _nowPlayingView?.ShowCurrent();
            PageTransitions.FadeIn(NowPlayingHost);
        }
        if (!open) _shell?.NowPlayingModel.ClearSelection?.Invoke();
        Host.Visibility = mini || open ? Visibility.Collapsed : Visibility.Visible;
        NavHost.Visibility = SearchBox.Visibility = TitleTools.Visibility = mini || _shell is null || _editingSignIn ? Visibility.Collapsed : Visibility.Visible;
        NowPlayingTools.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        FitTitleBar();
        // The title bar control also sets the window's title; the taskbar keeps the song's.
        FollowPlayback();
        // WinUI would give the keyboard of the view that went to some button that Space then presses.
        if (changed) Threading.Dispatcher.UIThread.Post(() => { if (FocusedSearch is null) FocusPlayer(); });
    }

    private bool _miniPlayerOpen;

    /// <summary>The keyboard goes to Play in the view on screen.</summary>
    private void FocusPlayer(bool evenFromText = false)
    {
        if (_miniPlayerOpen) _miniPlayerView?.FocusPlayer();
        else if (_nowPlayingOpen) _nowPlayingView?.FocusPlayer();
        else (Host.Content as ShellView)?.FocusPlayer(evenFromText);
    }

    private Windows.Graphics.RectInt32? _fullBounds;
    private OverlappedPresenter? _overlapped;
    private bool _wasMaximized;

    /// <summary>The mini player: the window becomes a compact overlay of 320 × 320, always on top, dragged by its top
    /// strip; back in the full window it returns to its place, size and maximised state. A minimised or maximised
    /// window is restored first, so the place kept is the normal one.</summary>
    private void ShowMiniPlayer()
    {
        var on = _shell?.MiniPlayer == true;
        ShowNowPlaying();
        if (on)
        {
            _overlapped = AppWindow.Presenter as OverlappedPresenter;
            _wasMaximized = _overlapped?.State == OverlappedPresenterState.Maximized;
            if (_overlapped?.State is OverlappedPresenterState.Minimized or OverlappedPresenterState.Maximized) _overlapped.Restore();
            _fullBounds = new Windows.Graphics.RectInt32(AppWindow.Position.X, AppWindow.Position.Y, AppWindow.Size.Width, AppWindow.Size.Height);
            SetTitleBar(_miniPlayerView?.DragArea);
            AppWindow.SetPresenter(AppWindowPresenterKind.CompactOverlay);
            AppWindow.Resize(new SizeInt32((int)(320 * Scale), (int)(320 * Scale)));
        }
        else
        {
            if (_overlapped is { } overlapped) AppWindow.SetPresenter(overlapped);
            else AppWindow.SetPresenter(AppWindowPresenterKind.Overlapped);
            SetTitleBar(AppTitleBar);
            if (_fullBounds is { } bounds) AppWindow.MoveAndResize(bounds);
            if (_wasMaximized) _overlapped?.Maximize();
            _fullBounds = null;
        }
    }

    private void UpdateBack()
    {
        BackButton.Visibility = _shell is null || _editingSignIn ? Visibility.Collapsed : Visibility.Visible;
        BackButton.IsEnabled = _shell?.GoBack.CanExecute(null) == true;
    }

    private void OnBack(object sender, RoutedEventArgs e) => _shell?.GoBack.Execute(null);

    private void OnNpMute(object sender, RoutedEventArgs e) => _shell?.Playback.ToggleMute.Execute(null);

    private void OnNpClose(object sender, RoutedEventArgs e)
    {
        if (_shell is { } shell) shell.NowPlaying = false;
    }

    private void OnSettings(object sender, RoutedEventArgs e)
    {
        if (_shell is not { } shell || shell.Navigator.Current is Pages.SettingsPageViewModel) return;
        shell.NowPlaying = false;
        shell.Navigator.Push(new Pages.SettingsPageViewModel(shell.Services, shell.Playback), inheritSection: false);
    }

    private void OnSideButton(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (_shell is not { } shell || e.Pointer.PointerDeviceType != Microsoft.UI.Input.PointerDeviceType.Mouse) return;
        var point = e.GetCurrentPoint(Root).Properties;
        var command = point.IsXButton1Pressed ? shell.GoBack : point.IsXButton2Pressed ? shell.GoForward : null;
        if (command is null) return;
        if (command.CanExecute(null)) command.Execute(null);
        e.Handled = true;
    }

    private TitleNav? _nav;
    private DjAndQueues? _djAndQueues;
    private DeviceButtons? _playOn;

    /// <summary>Below this window width some names in the title bar give way, and the player bar's volume is shorter.</summary>
    internal const double NarrowWindow = 1200;

    /// <summary>The title bar's step with large text.</summary>
    private const double NarrowForLargeText = 1500;

    /// <summary>The queue's plate says that its column is there, whoever opened it. Offline there is no queue at all.</summary>
    private void ShowQueueTools()
    {
        QueueButton.IsChecked = _shell?.ShowQueueColumn == true;
        QueueTools.Visibility = _shell?.IsConnected == true ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>Windows' text size from which the sections' names take too much of a narrow title bar.</summary>
    private const double LargeText = 1.5;

    /// <summary>In a narrow window the sections show only their signs, and another device in Now Playing its glyph and dot.</summary>
    private void FitTitleBar()
    {
        if (_nav is null) return;
        _nav.Compact = _playOn!.Compact = Root.ActualWidth < (_textSize.TextScaleFactor >= LargeText ? NarrowForLargeText : NarrowWindow);
        PlaceSearch();
        FitDragArea();
    }

    private const double SearchWidth = 240, LeastSearchWidth = 100;

    /// <summary>What stays free on each side of the search box, to drag the window.</summary>
    private const double SearchGap = 24;

    /// <summary>The search box is in the middle of the window. When the right side needs the room it moves aside, and only
    /// then it gets shorter.</summary>
    private void PlaceSearch()
    {
        if (SearchBox.Visibility != Visibility.Visible || BarContent.XamlRoot is null) return;
        double X(UIElement element) => element.TransformToVisual(Root).TransformPoint(default).X;
        var start = X(BarContent);
        var left = start + NavHost.ActualWidth + SearchGap;
        var right = X(TitleTools) - SearchGap;
        var width = Math.Clamp(right - left, LeastSearchWidth, SearchWidth);
        var x = Math.Max(left, Math.Min((Root.ActualWidth - width) / 2, right - width));
        var margin = new Thickness(Math.Round(x - start), 0, 0, 0);
        if (SearchBox.Width != width) SearchBox.Width = width;
        if (SearchBox.Margin != margin) SearchBox.Margin = margin;
    }

    /// <summary>Once it is laid out: the bar does not notice that its content takes the pointer in other places.</summary>
    private void FitDragArea() =>
        Threading.Dispatcher.UIThread.Post(() => AppTitleBar.RecomputeDragRegions(), Microsoft.UI.Dispatching.DispatcherQueuePriority.Low);

    /// <summary>Ctrl+F: the keyboard goes into the search box, with its words selected.</summary>
    private void OpenSearch()
    {
        if (SearchBox.Visibility != Visibility.Visible) return;
        SearchBox.Focus(FocusState.Keyboard);
        FocusedSearch?.SelectAll();
    }

    /// <summary>The text field in the search box, while it has the keyboard.</summary>
    private TextBox? FocusedSearch
    {
        get
        {
            if (Root.XamlRoot is not { } root || FocusManager.GetFocusedElement(root) is not TextBox box) return null;
            return IsInSearch(box) ? box : null;
        }
    }

    private bool IsInSearch(object? element)
    {
        var at = element as DependencyObject;
        while (at is not null && at != SearchBox) at = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(at);
        return at is not null;
    }

    /// <summary>The keyboard goes from the search box to what plays, so Space plays and pauses again.</summary>
    private void LeaveSearch()
    {
        if (FocusedSearch is not null) FocusPlayer(evenFromText: true);
    }

    /// <summary>A click beside the search box takes the keyboard out of it. Empty space takes no focus by itself.</summary>
    private void OnPressed(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (_shell is { } shell) shell.OpensByKey = false;
        // What was clicked takes the keyboard first, if it wants it.
        if (FocusedSearch is not null && !IsInSearch(e.OriginalSource)) Threading.Dispatcher.UIThread.Post(LeaveSearch);
    }

    private void OnSearchKey(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs e)
    {
        if (e.Key != Windows.System.VirtualKey.Escape) return;
        _typed++;
        SearchBox.Text = "";
        LeaveSearch();
        Search("");
        e.Handled = true;
    }

    /// <summary>On the results page the box shows the words searched for, elsewhere it is empty.</summary>
    private void ShowSearched()
    {
        if (_searching) return;
        var words = _shell is { NowPlaying: false, Navigator.Current: Pages.SearchPageViewModel page } ? page.Query : "";
        if (SearchBox.Text.Trim() != words.Trim()) SearchBox.Text = words;
    }

    /// <summary>The results are about to show: the pages change on the way, and the box keeps what is typed.</summary>
    private bool _searching;

    private Pages.SearchPageViewModel? Search(string words)
    {
        _searching = true;
        try
        {
            return _shell?.ShowResults(words);
        }
        finally
        {
            _searching = false;
        }
    }

    private int _typed;

    /// <summary>The results follow what is typed, once the typing pauses.</summary>
    private async void OnSearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        var turn = ++_typed;
        await Task.Delay(200);
        if (turn == _typed && !_closing) Search(sender.Text);
    }

    private void OnSearchSubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        _typed++;
        if (Search(args.QueryText) is not { } results) return;
        LeaveSearch();
        results.OpenBest();
    }

    /// <summary>Ctrl+Q and the jump list's Quit Segno: quits even while music plays.</summary>
    private void Quit()
    {
        _quitting = true;
        // Window.Close() raises no AppWindow.Closing: the same shutdown runs here, so the holder releases and the push
        // connection closes with 4000 "quit".
        _ = QuitAsync();
    }

    private async Task QuitAsync()
    {
        if (_closing) return;
        if (_fullBounds is null) WindowPlacement.Save(AppWindow);
        if (_services is null)
        {
            _closing = true;
            Close();
            return;
        }
        _closing = true;
        AppWindow.Hide();
        try
        {
            await _services.EndAsync();
        }
        finally
        {
            // Never a hidden app that keeps the next start out.
            Threading.Dispatcher.UIThread.End();
            Close();
        }
    }

    private bool _quitting;

    /// <summary>
    /// The close button: with "Keep playing when the window is closed" on and music playing here, the app only minimises
    /// (playback, Play on, media keys and the media card go on); otherwise it quits, the holder releasing its lease and
    /// the push connection closing with 4000 "quit".
    /// </summary>
    private async void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_fullBounds is null) WindowPlacement.Save(AppWindow);
        if (_closing || _services is null) return;
        args.Cancel = true;
        if (!_quitting && _shell?.KeepPlayingWhenClosed == true && _services.Music.PlaysHere)
        {
            // The mini player's presenter cannot minimise: the full window comes back first.
            if (_shell is { MiniPlayer: true } shell) shell.MiniPlayer = false;
            if (AppWindow.Presenter is OverlappedPresenter presenter)
            {
                presenter.Minimize();
                return;
            }
        }
        await QuitAsync();
    }
}
