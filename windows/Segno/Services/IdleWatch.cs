using Segno.Core;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Services;

/// <summary>Opens Now Playing by itself while music plays here or on the followed device, by <see cref="IdleRule"/>. Never in
/// a minimised window or over an open menu or dialog.</summary>
internal sealed class IdleWatch
{
    private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromSeconds(1) };
    private readonly IdleRule _rule = new();
    private readonly Window _window;
    private readonly UIElement _root;
    private readonly PointerEventHandler _pointer;
    private readonly KeyEventHandler _key;
    private bool _front = true;

    public IdleWatch(ShellViewModel shell, Window window, UIElement root)
    {
        (_window, _root) = (window, root);
        _pointer = (_, _) => Input();
        _key = (_, _) => Input();
        root.AddHandler(UIElement.PointerPressedEvent, _pointer, true);
        root.AddHandler(UIElement.PointerWheelChangedEvent, _pointer, true);
        root.AddHandler(UIElement.KeyDownEvent, _key, true);
        window.Activated += OnActivated;
        _timer.Tick += (_, _) =>
        {
            var may = shell is { ShowNowPlayingWhenIdle: true, NowPlaying: false, MiniPlayer: false } && shell.Playback.IsRunning
                && window.AppWindow.Presenter is OverlappedPresenter { State: not OverlappedPresenterState.Minimized };
            if (_rule.Step(Environment.TickCount64, may, _front, IsCovered())) shell.NowPlaying = true;
        };
        _timer.Start();
    }

    public void Stop()
    {
        _timer.Stop();
        _window.Activated -= OnActivated;
        _root.RemoveHandler(UIElement.PointerPressedEvent, _pointer);
        _root.RemoveHandler(UIElement.PointerWheelChangedEvent, _pointer);
        _root.RemoveHandler(UIElement.KeyDownEvent, _key);
    }

    private void Input() => _rule.Input(Environment.TickCount64);

    private void OnActivated(object sender, WindowActivatedEventArgs e) =>
        _front = e.WindowActivationState != WindowActivationState.Deactivated;

    /// <summary>A tooltip is no reason to wait: it stays as long as the pointer rests on its place.</summary>
    private bool IsCovered() => _root.XamlRoot is { } island
        && VisualTreeHelper.GetOpenPopupsForXamlRoot(island).Any(popup => popup.Child is not Microsoft.UI.Xaml.Controls.ToolTip);
}
