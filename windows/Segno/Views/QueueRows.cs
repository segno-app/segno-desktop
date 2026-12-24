using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Segno.WinUI.Views;

/// <summary>
/// What a list of the live queue's rows does, in the queue pane and in Now Playing: a click selects (Ctrl, Shift), a double
/// click or Enter plays, Del removes, and the menu has the rest. A click on a header selects its songs.
/// </summary>
internal sealed class QueueRows
{
    private readonly ListView _list;
    private readonly ShellViewModel _shell;
    private readonly IList<QueueRow> _rows;
    private IReadOnlyList<object> _keptSelection = [];
    private (QueueRow Row, int Index, FocusState State)? _keptFocus;

    /// <param name="list">Selects with <see cref="ListViewSelectionMode.Extended"/>.</param>
    /// <param name="rows">What it shows.</param>
    public QueueRows(ListView list, ShellViewModel shell, IList<QueueRow> rows)
    {
        (_list, _shell, _rows) = (list, shell, rows);
        list.SelectionChanged += OnSelectionChanged;
        list.DoubleTapped += OnDoubleTapped;
        // A list item uses Enter up for its selection.
        list.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler(OnKeyDown), true);
        list.ContextRequested += OnContextRequested;
    }

    private QueueColumnViewModel Queue => _shell.Queue;

    private IReadOnlyList<QueueSongRow> Selected => _list.SelectedItems.OfType<QueueSongRow>().ToList();

    /// <summary>Before an edit: the selected rows and the focused one. A moved row is taken out and put back, which the
    /// list does not remember.</summary>
    public void KeepPlace()
    {
        _keptSelection = _list.SelectedItems.ToList();
        _keptFocus = _list.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is ListViewItem item
            && _list.ItemFromContainer(item) is QueueRow row
                ? (row, _list.IndexFromContainer(item), item.FocusState)
                : null;
    }

    public void RestorePlace()
    {
        foreach (var row in _keptSelection.OfType<QueueRow>())
            if (_rows.Contains(row) && !_list.SelectedItems.Contains(row)) _list.SelectedItems.Add(row);
        if (_keptFocus is not var (focused, at, state) || _rows.Count == 0) return;
        // A removed row gives the focus to the one now in its place.
        var target = _rows.IndexOf(focused) is >= 0 and var kept ? kept : Math.Min(at, _rows.Count - 1);
        _list.UpdateLayout();
        if (_list.ContainerFromIndex(target) is Control container)
            container.Focus(state == FocusState.Unfocused ? FocusState.Programmatic : state);
    }

    /// <summary>Only songs stay selected: a clicked album or disc header selects its songs instead (with Ctrl, adds them),
    /// once this change settles.</summary>
    private void OnSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        var headers = e.AddedItems.Where(item => item is not QueueSongRow).OfType<QueueRow>().ToList();
        if (headers.Count == 0) return;
        var adds = (Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
            & Windows.UI.Core.CoreVirtualKeyStates.Down) != 0;
        // A Shift range that crosses a header brings it along: only the header goes then.
        var range = e.AddedItems.Count > headers.Count;
        Threading.Dispatcher.UIThread.Post(() =>
        {
            foreach (var header in _list.SelectedItems.Where(item => item is not QueueSongRow).ToList())
                _list.SelectedItems.Remove(header);
            if (range) return;
            var entries = headers.SelectMany(header => header.Entries).ToHashSet();
            if (!adds) _list.SelectedItems.Clear();
            foreach (var row in _rows.OfType<QueueSongRow>().Where(row => entries.Contains(row.Entry)))
                if (!_list.SelectedItems.Contains(row)) _list.SelectedItems.Add(row);
        });
    }

    private QueueRow? RowAt(object? source, out ListViewItem? item)
    {
        var at = source as DependencyObject;
        while (at is not null and not ListViewItem) at = VisualTreeHelper.GetParent(at);
        item = at as ListViewItem;
        return item is null ? null : _list.ItemFromContainer(item) as QueueRow;
    }

    private void OnDoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (RowAt(e.OriginalSource, out _) is QueueSongRow row) Queue.Play(row);
    }

    private void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        // Held down it would start the song again and again, or empty the queue.
        if (e.KeyStatus.WasKeyDown) return;
        switch (e.Key)
        {
            case VirtualKey.Delete when Selected.Count > 0:
                Queue.Remove(Selected);
                e.Handled = true;
                break;
            case VirtualKey.Enter when Selected.Count == 1:
                Queue.Play(Selected[0]);
                e.Handled = true;
                break;
        }
    }

    /// <summary>False: nothing was selected.</summary>
    public bool ClearSelection()
    {
        if (_list.SelectedItems.Count == 0) return false;
        _list.SelectedItems.Clear();
        return true;
    }

    /// <summary>The menu of the row under the pointer, or of the focused one (menu key, Shift+F10).</summary>
    private void OnContextRequested(UIElement sender, ContextRequestedEventArgs e)
    {
        var menu = RowAt(e.OriginalSource, out var item) switch
        {
            QueueSongRow song => SongMenu(song),
            QueueAlbumHeader header => HeaderMenu(header),
            _ => null,
        };
        if (menu is null) return;
        if (e.TryGetPosition(item, out var at)) menu.ShowAt(item, at);
        else menu.ShowAt(item);
        e.Handled = true;
    }

    /// <summary>A page opens under Now Playing, which goes for it.</summary>
    private void Open(Action page)
    {
        _shell.NowPlaying = false;
        page();
    }

    /// <summary>The song menu: for the selection when the song is in it, else for that song.</summary>
    private MenuFlyout SongMenu(QueueSongRow row)
    {
        var rows = Selected.Contains(row) ? Selected : [row];
        var services = _shell.Services;
        var menu = new MenuFlyout();
        menu.Items.Add(Menus.Item("Play", "\uE768", () => Queue.Play(row)));
        menu.Items.Add(Menus.Item("Play next", "\uE8A5", () => Queue.PlayNext(rows)));
        menu.Items.Add(new MenuFlyoutSeparator());
        if (row.AlbumId is { } albumId)
            menu.Items.Add(Menus.Item("Show album", "\uE93C", () => Open(() => services.OpenAlbum(albumId, row.Entry.Song?.AlbumName))));
        if (row.ArtistId is { } artistId)
            menu.Items.Add(Menus.Item("Show artist", "\uE77B", () => Open(() => services.OpenArtist(artistId, row.Entry.Song?.ArtistName))));
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(Menus.Item(rows.Count > 1 ? $"Remove {rows.Count} songs from queue" : "Remove from queue", "\uE74D",
            () => Queue.Remove(rows), "Del"));
        return menu;
    }

    /// <summary>An album block's menu: play it next, a new queue from here, show it, or remove the whole block.</summary>
    private MenuFlyout HeaderMenu(QueueAlbumHeader header)
    {
        var services = _shell.Services;
        var menu = new MenuFlyout();
        menu.Items.Add(Menus.Item("Play next", "\uE8A5", () => Queue.PlayNext([header])));
        menu.Items.Add(Menus.Item("New queue from here", "\uE710", () => Queue.NewQueueFromHere(header)));
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(Menus.Item("Show album", "\uE93C", () => Open(() => services.OpenAlbum(header.AlbumId, header.Album))));
        if (header.ArtistId is { } artistId) menu.Items.Add(Menus.Item("Show artist", "\uE77B", () => Open(() => services.OpenArtist(artistId))));
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(Menus.Item("Remove album from queue", "\uE74D", () => Queue.Remove([header])));
        return menu;
    }
}
