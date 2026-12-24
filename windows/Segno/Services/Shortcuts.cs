using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Segno.WinUI.Services;

/// <summary>Every keyboard shortcut of the signed-in window; tooltips and menus name these keys.</summary>
internal sealed class Shortcuts(UIElement root, ShellViewModel shell, Action openSearch, Action quit)
{
    /// <summary>A key of the window: <see cref="TextKey"/> marks one a text field uses itself (or, with Ctrl+Alt, types a
    /// character with: AltGr), which then stays the field's. <see cref="Run"/> answers whether it took the key. Only
    /// <see cref="InMiniPlayer"/> keys work there, and only <see cref="Repeats"/> ones repeat while held.</summary>
    private sealed record Shortcut(VirtualKeyModifiers Modifiers, VirtualKey Key, Func<bool> Run, bool TextKey = false,
        bool InMiniPlayer = false, bool Repeats = false);

    /// <summary>The key going down now was already down (read by the accelerators, which are not told).</summary>
    private bool _keyRepeats;

    public void Listen()
    {
        const VirtualKeyModifiers none = VirtualKeyModifiers.None, ctrl = VirtualKeyModifiers.Control,
            alt = VirtualKeyModifiers.Menu, ctrlAlt = ctrl | alt, ctrlShift = ctrl | VirtualKeyModifiers.Shift;

        static Func<bool> Do(RelayCommand command, object? parameter = null) => () =>
        {
            if (!command.CanExecute(parameter)) return false;
            command.Execute(parameter);
            return true;
        };
        // F5 and Ctrl+R: the page again, or on Can't Connect the next attempt.
        bool Again() => shell.IsOffline ? Do(shell.Retry)() : Do(shell.Refresh)();

        var shortcuts = new List<Shortcut>
        {
            new(none, VirtualKey.Space, Do(shell.PlayPause), TextKey: true, InMiniPlayer: true),
            new(ctrl, VirtualKey.Left, Do(shell.PreviousSong), TextKey: true, InMiniPlayer: true),
            new(ctrl, VirtualKey.Right, Do(shell.NextSong), TextKey: true, InMiniPlayer: true),
            new(ctrl, VirtualKey.PageUp, Do(shell.PreviousAlbum)),
            new(ctrl, VirtualKey.PageDown, Do(shell.NextAlbum)),
            new(ctrlAlt, VirtualKey.Right, Do(shell.SkipAlbum), TextKey: true),
            new(ctrl, VirtualKey.Up, Do(shell.VolumeUp), TextKey: true, InMiniPlayer: true, Repeats: true),
            new(ctrl, VirtualKey.Down, Do(shell.VolumeDown), TextKey: true, InMiniPlayer: true, Repeats: true),
            new(ctrl, VirtualKey.M, Do(shell.Mute), InMiniPlayer: true),
            new(ctrlAlt, VirtualKey.Q, Do(shell.ToggleQueue), TextKey: true),
            new(ctrl, VirtualKey.Back, Do(shell.NewQueue), TextKey: true),
            new(ctrl, VirtualKey.S, Do(shell.SaveQueueAsPlaylist)),
            new(ctrl, VirtualKey.L, Do(shell.GoToCurrentSong)),
            new(ctrl, VirtualKey.Number1, Do(shell.ShowHome)),
            new(ctrl, VirtualKey.Number2, Do(shell.ShowArtists)),
            new(ctrl, VirtualKey.Number3, Do(shell.ShowAlbums)),
            new(alt, VirtualKey.Left, Do(shell.GoBack)),
            new(alt, VirtualKey.Right, Do(shell.GoForward)),
            new(none, VirtualKey.GoBack, Do(shell.GoBack)),
            new(none, VirtualKey.GoForward, Do(shell.GoForward)),
            new(none, VirtualKey.F5, Again),
            new(ctrl, VirtualKey.R, Again),
            new(ctrl, VirtualKey.F, () => { openSearch(); return true; }),
            new(none, VirtualKey.Escape, () =>
            {
                if (!shell.NowPlaying) return false;
                if (shell.NowPlayingModel.ClearSelection?.Invoke() == true) return true;
                shell.NowPlaying = false;
                return true;
            }),
            new(ctrlAlt, VirtualKey.N, Do(shell.ToggleNowPlaying), TextKey: true),
            new(ctrlShift, VirtualKey.M, Do(shell.ToggleMiniPlayer), InMiniPlayer: true),
            new(ctrl, VirtualKey.Q, () => { quit(); return true; }, InMiniPlayer: true),
        };
        for (var rating = 0; rating <= 5; rating++)
            shortcuts.Add(new(none, VirtualKey.Number0 + rating, Do(shell.Rate, rating), TextKey: true));

        // True: the key is used up. False: it goes on to the control that has the focus.
        bool Press(Shortcut shortcut)
        {
            if (KeyIsTaken(shortcut)) return false;
            if (shell.MiniPlayer && !shortcut.InMiniPlayer || _keyRepeats && !shortcut.Repeats) return true;
            return shortcut.Run();
        }

        // Keys with Ctrl or Alt run before the focused control sees them: the seek bar, the stars and list rows would
        // take the arrows whatever is held. The others are accelerators, so a focused control comes first.
        foreach (var shortcut in shortcuts.Where(shortcut => shortcut.Modifiers == none))
        {
            var accelerator = new KeyboardAccelerator { Key = shortcut.Key };
            accelerator.Invoked += (_, e) => e.Handled = Press(shortcut);
            root.KeyboardAccelerators.Add(accelerator);
        }
        root.PreviewKeyDown += (_, e) =>
        {
            _keyRepeats = e.KeyStatus.WasKeyDown;
            var held = HeldModifiers();
            // A focused song would take Space to select itself.
            if (held == none && !(e.Key == VirtualKey.Space && IsSong(Focused))) return;
            if (shortcuts.Find(shortcut => shortcut.Key == e.Key && shortcut.Modifiers == held) is { } pressed)
                e.Handled = Press(pressed);
        };
        root.PreviewKeyUp += (_, _) => _keyRepeats = false;
    }

    private static VirtualKeyModifiers HeldModifiers()
    {
        static bool Down(VirtualKey key) => Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key)
            .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        var held = VirtualKeyModifiers.None;
        if (Down(VirtualKey.Control)) held |= VirtualKeyModifiers.Control;
        if (Down(VirtualKey.Menu)) held |= VirtualKeyModifiers.Menu;
        if (Down(VirtualKey.Shift)) held |= VirtualKeyModifiers.Shift;
        if (Down(VirtualKey.LeftWindows) || Down(VirtualKey.RightWindows)) held |= VirtualKeyModifiers.Windows;
        return held;
    }

    private object? Focused => root.XamlRoot is { } island ? FocusManager.GetFocusedElement(island) : null;

    /// <summary>A song in a list: Space plays and pauses there too, since a click leaves the keyboard on it. With Ctrl it adds
    /// the song to the selection or takes it out.</summary>
    private static bool IsSong(object? focused) => focused is Views.Rows.SongRowView or ListViewItem { Content: QueueRow };

    /// <summary>A dialog keeps the window behind it still; a text field keeps its own keys, and Space presses a focused
    /// button, toggle, list item (not a song) or combo box.</summary>
    private bool KeyIsTaken(Shortcut shortcut)
    {
        if (root.XamlRoot is not { } island) return false;
        if (VisualTreeHelper.GetOpenPopupsForXamlRoot(island).Any(popup => popup.Child is ContentDialog)) return true;
        var focused = FocusManager.GetFocusedElement(island);
        if (shortcut.TextKey && focused is TextBox or PasswordBox or RichEditBox) return true;
        return shortcut is { Key: VirtualKey.Space, Modifiers: VirtualKeyModifiers.None } && !IsSong(focused)
            && focused is ButtonBase or ToggleSwitch or SelectorItem or ItemContainer or ComboBox
                or MenuFlyoutItem or Controls.AlbumCard;
    }
}
