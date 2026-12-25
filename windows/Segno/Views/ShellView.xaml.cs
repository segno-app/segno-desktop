using System.ComponentModel;
using Segno.Core;
using Segno.WinUI.Controls;
using Segno.WinUI.Navigation;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Segno.WinUI.Views;

/// <summary>
/// The library window below the title bar: the page on the content layer, the queue as a column
/// at the right when open, and the player bar across the foot. The sections are in the title bar (<see cref="TitleNav"/>).
/// </summary>
public sealed partial class ShellView : UserControl
{
    public ShellView(ShellViewModel shell)
    {
        Shell = shell;
        InitializeComponent();
        BarHost.Content = new PlayerBar(shell);
        QueueHost.Child = new QueuePane(shell);
        SetUpQueueWidth();
        shell.Navigator.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(Navigator.Current)) ShowPage();
        };
        shell.SaveQueueRequested += () =>
        {
            if (XamlRoot is { } root && SaveQueueViewModel.For(shell.Services) is { } model)
                _ = SaveQueueDialog.ShowAsync(model, root);
        };
        ShowPage();
        OfflineReason.RegisterPropertyChangedCallback(TextBlock.TextProperty, (_, _) => AnnounceOffline());
        shell.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(ShellViewModel.IsOffline)) AnnounceOffline();
        };
    }

    /// <summary>Once the page is there: before that a screen reader does not find the text.</summary>
    private void AnnounceOffline()
    {
        if (Shell.IsOffline) DispatcherQueue.TryEnqueue(() => LiveText.Announce(OfflineReason));
    }

    public ShellViewModel Shell { get; }

    /// <summary>The keyboard starts on the player bar's Play, so Space plays. With Play off (nothing queued yet) the page
    /// itself takes the focus, where Space plays as well; a text field keeps it.</summary>
    public void FocusPlayer(bool evenFromText = false)
    {
        // Segno can answer before the first layout: without a XamlRoot yet, the focus is set once the view is loaded.
        if (XamlRoot is not { } root)
        {
            Loaded -= FocusOnceLoaded;
            Loaded += FocusOnceLoaded;
            return;
        }
        if (!evenFromText && FocusManager.GetFocusedElement(root) is TextBox or PasswordBox or RichEditBox) return;
        if (BarHost.Content is PlayerBar bar && bar.FocusPlay()) return;
        IsTabStop = true;
        Focus(FocusState.Programmatic);
    }

    private void FocusOnceLoaded(object sender, RoutedEventArgs e)
    {
        Loaded -= FocusOnceLoaded;
        FocusPlayer();
    }

    /// <summary>Raised when the person wants to sign in again (Can't connect → Edit sign-in…).</summary>
    public event Action? EditSignInRequested;

    public string OfflineServer => Shell.Services.Account.Host;

    private PageViewModel? _shownPage;

    private bool _hostB;
    private PageFocus? _awaited;

    private void ShowPage()
    {
        var page = Shell.Navigator.Current;
        var from = _shownPage;
        _shownPage = page;
        var animate = page is not null && from is not null && from != page;
        var shown = _hostB ? PageHostB : PageHost;
        if (animate)
        {
            // The new page goes into the other host, on top; the page being left fades out under it.
            // WinUI would give the keyboard of the page being left to some button that Space then presses.
            _awaited?.Stop();
            var focused = XamlRoot is { } root ? FocusManager.GetFocusedElement(root) as DependencyObject : null;
            var hadKeyboard = DeviceButtons.IsWithin(focused, shown);
            // The search box gives the keyboard to the player bar before it opens the best hit.
            var brings = Shell.OpensByKey && Shell.Navigator.LastMove == NavigationMove.Push && (hadKeyboard || DeviceButtons.IsWithin(focused, BarHost));
            if (hadKeyboard) FocusPlayer();
            _hostB = !_hostB;
            var next = _hostB ? PageHostB : PageHost;
            Canvas.SetZIndex(next, 1);
            Canvas.SetZIndex(shown, 0);
            shown.IsHitTestVisible = false;
            next.IsHitTestVisible = true;
            next.Content = PageViews.For(page!);
            if (brings) _awaited = new PageFocus(next, page!);
            PageTransitions.Leave(shown);
            PageTransitions.Enter(next, from, page!, Shell.Navigator.LastMove);
        }
        else shown.Content = page is null ? null : PageViews.For(page);
    }

    private void OnEditSignIn(object sender, RoutedEventArgs e) => EditSignInRequested?.Invoke();


    // ---- Queue width ----
    private const string QueueWidthKey = "queue-width";
    private double? _queueChoice = QueueColumnWidth.Parse(LocalSettings.Get(QueueWidthKey));
    private double _dragStartWidth;

    /// <summary>The queue column takes its width from <see cref="QueueColumnWidth"/>: dragging its left edge sets it (kept
    /// across restarts), a double-click goes back to the width that follows the window.</summary>
    private void SetUpQueueWidth()
    {
        SizeChanged += (_, _) => FitQueue();
        QueueGrip.Dragged += moved =>
        {
            if (moved == 0 && _dragStartWidth == 0) return;
            if (_dragStartWidth == 0) _dragStartWidth = QueueHost.Width;
            QueueHost.Width = QueueColumnWidth.Fit(_dragStartWidth + moved, ActualWidth);
        };
        QueueGrip.Finished += () =>
        {
            if (_dragStartWidth == 0) return;
            _dragStartWidth = 0;
            _queueChoice = QueueHost.Width;
            LocalSettings.Set(QueueWidthKey, QueueColumnWidth.Save(QueueHost.Width));
        };
        QueueGrip.Reset += () =>
        {
            _queueChoice = null;
            LocalSettings.Set(QueueWidthKey, "");
            FitQueue();
        };
    }

    private void FitQueue()
    {
        if (ActualWidth > 0) QueueHost.Width = QueueColumnWidth.For(_queueChoice, ActualWidth);
    }
}
