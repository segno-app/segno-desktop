using Segno.Client;
using Segno.WinUI.Controls;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;

namespace Segno.WinUI.Views;

/// <summary>
/// The flyouts of Play on, DJ and Queues: a title, maybe with a line of words under it, the rows, and for Queues the commands at the
/// foot. Each follows its view model while open.
/// </summary>
public static class BarFlyouts
{
    public static void ShowPlayOn(Button anchor, ShellViewModel shell, FlyoutPlacementMode placement)
    {
        var model = new PlayOnViewModel(shell.Services);
        var rows = new StackPanel();
        var note = Caption("");
        note.Margin = new Thickness(12, 0, 12, 12);
        void Fill()
        {
            var followed = shell.Playback.IsFollowing ? shell.Playback.FollowedName : null;
            note.Text = followed is null ? "" : $"Volume is set on {followed} while it plays.";
            note.Visibility = followed is null ? Visibility.Collapsed : Visibility.Visible;
            Refill(rows, model.Rows.Select(row => (row.Key, Row(() => PlayOnRow(row)))));
        }
        Fill();
        var panel = Panel("Play on", null);
        panel.Children.Add(note);
        panel.Children.Add(Hairline(0));
        panel.Children.Add(new ScrollViewer { Content = rows, MaxHeight = 420 });
        var flyout = Show(anchor, panel, 300, placement);
        model.PropertyChanged += (_, _) => Fill();
        model.Chosen += flyout.Hide;
        flyout.Closed += (_, _) => model.Detach();
    }

    public static void ShowStations(Button anchor, ShellViewModel shell)
    {
        var model = new DjFlyoutViewModel(shell.Services);
        var rows = new StackPanel();
        Flyout? flyout = null;
        void Fill()
        {
            Refill(rows, model.Rows.Select(row => (row.Key, Row(() => StationRow(row, () => flyout?.Hide())))), model.Rows.Count == 0 ? model.Failure : null);
        }
        Fill();
        var panel = Panel("DJ", "Let Segno's DJ pick your music, one album at a time.");
        panel.Children.Add(rows);
        flyout = Show(anchor, panel, 360, FlyoutPlacementMode.Bottom);
        model.PropertyChanged += (_, _) => Fill();
        flyout.Closed += (_, _) => model.Detach();
    }

    public static void ShowQueues(Button anchor, ShellViewModel shell)
    {
        var model = new QueuesFlyoutViewModel(shell.Services);
        var rows = new StackPanel();
        var turn = 0;
        // Those in sight first: all of them take long enough to hold the menu up.
        async void Fill()
        {
            var mine = ++turn;
            var fresh = model.Rows.Select(row => (row.Key, Row(() => QueueRow(row)))).ToList();
            for (var most = QueuesInSight; !Refill(rows, fresh, most: most); most += QueuesInSight)
            {
                await UiPause.NextFrame();
                if (mine != turn) return;
            }
        }
        Fill();
        var panel = Panel("Queues", null);
        panel.Children.Add(new ScrollViewer { Content = rows, MaxHeight = 420 });
        panel.Children.Add(Hairline(4));
        panel.Children.Add(Action("New queue", "\uE710", "Ctrl+Backspace", VirtualKey.Back, model.NewQueue));
        var save = Action("Save as playlist…", "\uE8FD", "Ctrl+S", VirtualKey.S, shell.SaveQueueAsPlaylist);
        panel.Children.Add(save);
        var flyout = Show(anchor, panel, 380, FlyoutPlacementMode.Bottom);
        save.Click += (_, _) => flyout.Hide();
        model.PropertyChanged += (_, _) => Fill();
        model.Chosen += flyout.Hide;
        flyout.Closed += (_, _) =>
        {
            turn++;
            model.Detach();
        };
    }

    private const int QueuesInSight = 8;

    /// <summary>Brings the rows up to date after a line that says what failed: only a row that shows something else is made
    /// anew, since the music changes often and there can be fifty queues. The keyboard stays where it was. False: there
    /// are more than <paramref name="most"/>, and the rest is still to be added.</summary>
    private static bool Refill(StackPanel rows, IEnumerable<(string Key, Func<FrameworkElement> Make)> fresh, string? failure = null, int most = int.MaxValue)
    {
        var wanted = fresh.ToList();
        if (failure is not null) wanted.Insert(0, (failure, () => Padded(Caption(failure))));
        while (rows.Children.Count > wanted.Count) rows.Children.RemoveAt(rows.Children.Count - 1);
        var focused = rows.XamlRoot is { } root ? FocusManager.GetFocusedElement(root) as Control : null;
        for (var i = 0; i < wanted.Count; i++)
        {
            var old = i < rows.Children.Count ? (FrameworkElement)rows.Children[i] : null;
            if (old?.Tag as string == wanted[i].Key) continue;
            if (old is null && i >= most) return false;
            var row = wanted[i].Make();
            row.Tag = wanted[i].Key;
            var state = old is not null && old == focused ? focused.FocusState : FocusState.Unfocused;
            if (old is null) rows.Children.Add(row);
            else rows.Children[i] = row;
            if (state == FocusState.Unfocused) continue;
            // At once, as another change may follow right away; a new row takes the focus only when it is laid out.
            rows.UpdateLayout();
            row.Focus(state);
        }
        return true;
    }

    // ---- Rows ----

    private static Func<FrameworkElement> Row(Func<FrameworkElement> make) => make;

    private static Button PlayOnRow(PlayOnRow row)
    {
        var circle = new Border
        {
            Width = 28, Height = 28, CornerRadius = new CornerRadius(14),
            Background = Res.Brush(row.IsCurrent ? "InkBrush" : "PlateHoverBrush"),
            Child = new FontIcon { Glyph = row.Glyph, FontSize = 14, Foreground = Res.Brush(row.IsCurrent ? "InkOnWhiteBrush" : "InkBrush") },
        };
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, VerticalAlignment = VerticalAlignment.Center };
        line.Children.Add(new TextBlock { Text = row.Name, VerticalAlignment = VerticalAlignment.Center });
        if (row.HasStatus) line.Children.Add(Caption(row.Status!));
        var grid = Columns(circle, line, Trailer(row.ShowsCheck, row.IsPending));
        return Tile(grid, 44, row.Choose, row.HasStatus ? $"{row.Name}, {row.Status}" : row.Name);
    }

    private static Button StationRow(StationRow row, Action chosen)
    {
        // The album colour only for what plays.
        var ink = Res.Brush(row.IsRunning ? "AlbumAccentBrush" : "InkSoftBrush");
        UIElement icon = row.HasIconPath
            ? new Microsoft.UI.Xaml.Shapes.Path { Data = (Geometry)Microsoft.UI.Xaml.Markup.XamlBindingHelper.ConvertValue(typeof(Geometry), row.IconPath), Stroke = ink, Fill = row.Station.Icon == "sparkle" ? ink : null, StrokeThickness = 1.4, Width = 16, Height = 16, Stretch = Stretch.Uniform }
            : row.Icon.Length == 0 ? Segno.WinUI.Controls.DjIcon.Create(ink) : new FontIcon { Glyph = row.Icon, FontSize = 16, Foreground = ink };
        var tile = new Border
        {
            Width = 32, Height = 32, CornerRadius = new CornerRadius(4),
            Background = Res.Brush("PlateBrush"), Child = icon,
        };
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(new TextBlock { Text = row.Name, Foreground = row.IsRunning ? Res.Brush("AlbumTextBrush") : Primary });
        var description = Caption(row.Summary.Length > 0 ? row.Summary : row.Description);
        description.TextTrimming = TextTrimming.CharacterEllipsis;
        text.Children.Add(description);
        var button = Tile(Columns(tile, text, Trailer(row.IsRunning, false)), 52, row.Choose, row.Name);
        button.Click += (_, _) => chosen();
        return button;
    }

    /// <summary>As on the Mac: the words in a column of one width, so that the covers of all rows begin at one line.</summary>
    private static Button QueueRow(QueueSummaryRow row)
    {
        var title = new MarkedName(new TextBlock { Text = row.Title });
        title.Show(row.Mark, lit: row.Mark is not null);
        var about = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, HorizontalAlignment = HorizontalAlignment.Left };
        if (row.Player is { Glyph.Length: > 0 } player)
            about.Children.Add(new FontIcon { Glyph = player.Glyph, FontSize = 14, Width = 16, Height = 16, Foreground = Res.Brush("InkSecondaryBrush") });
        about.Children.Add(Caption(row.Time));
        ToolTipService.SetToolTip(about, row.Player?.Name);
        var words = new StackPanel { Width = 150, VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(title);
        words.Children.Add(about);
        var covers = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        foreach (var album in row.Albums) covers.Children.Add(QueuedCover(album, isAlone: row.Albums.Count == 1 && !row.CutBefore));
        // To the row's edge, past its padding.
        var strip = new FadingEdges(covers, 194, 30, fadesStart: row.CutBefore ? 20 : 0, fadesEnd: row.CutAfter ? 30 : 0)
        {
            Margin = new Thickness(0, 0, -10, 0), VerticalAlignment = VerticalAlignment.Center,
        };
        var body = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        body.Children.Add(words);
        body.Children.Add(strip);
        var button = Tile(body, 52, row.Open, row.Words);
        // The whole height: a button cuts off what its content draws outside itself, and the bar is below the words.
        button.VerticalContentAlignment = VerticalAlignment.Stretch;
        return button;
    }

    /// <summary>Dim when it was played. The one the queue goes on in has a ring, and a bar for how far it got.</summary>
    private static Grid QueuedCover(QueuedAlbum album, bool isAlone)
    {
        const double size = 30;
        var cover = new Grid { Width = size, Height = size };
        cover.Children.Add(new CoverImage { Width = size, Height = size, CoverId = album.Cover?.Id, Opacity = album.Played ? 0.38 : 1 });
        if (album.Resume is { } done)
        {
            if (!isAlone) cover.Children.Add(new Border
            {
                Margin = new Thickness(-2), CornerRadius = new CornerRadius(6), BorderThickness = new Thickness(1.5), BorderBrush = Res.Brush("QueueRingBrush"),
            });
            if (album.SongCount > 1)
            {
                cover.Children.Add(Bar(size, "QueueTrackBrush"));
                if (done > 0) cover.Children.Add(Bar(size * done, "QueueBarBrush"));
            }
        }
        ToolTipService.SetToolTip(cover, Formatting.Facts(album.Title, album.ArtistName));
        return cover;
    }

    private static Rectangle Bar(double width, string brush) => new()
    {
        Width = width, Height = 2, RadiusX = 1, RadiusY = 1, Fill = Res.Brush(brush), Margin = new Thickness(0, 0, 0, -6),
        HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Bottom,
    };

    // ---- Parts ----

    private static Flyout Show(Button anchor, StackPanel content, double width, FlyoutPlacementMode placement)
    {
        var style = new Style(typeof(FlyoutPresenter));
        style.Setters.Add(new Setter(FrameworkElement.MinWidthProperty, width));
        style.Setters.Add(new Setter(FrameworkElement.MaxWidthProperty, width));
        style.Setters.Add(new Setter(Control.PaddingProperty, new Thickness(6, 14, 6, 6)));
        style.Setters.Add(new Setter(Control.CornerRadiusProperty, new CornerRadius(8)));
        // Without its padding and the line around it: any wider, and it gets a scroll bar.
        content.Width = width - 14;
        var flyout = new Flyout { Content = content, FlyoutPresenterStyle = style, Placement = placement };
        // A button without a plate of its own has the one of the pointer while its menu is open.
        if (anchor.Background is SolidColorBrush { Color.A: 0 } none)
        {
            anchor.Background = Res.Brush("SubtleFillColorSecondaryBrush");
            flyout.Closed += (_, _) => anchor.Background = none;
        }
        flyout.ShowAt(anchor);
        return flyout;
    }

    private static StackPanel Panel(string title, string? subtitle)
    {
        var panel = new StackPanel();
        var head = new StackPanel { Padding = new Thickness(12, 0, 12, 6) };
        head.Children.Add(new TextBlock { Text = title, FontWeight = FontWeights.SemiBold });
        if (subtitle is not null) head.Children.Add(Caption(subtitle));
        panel.Children.Add(head);
        return panel;
    }

    private static Rectangle Hairline(double top) => new()
    {
        Height = 1, Margin = new Thickness(4, top, 4, 4), Fill = Res.Brush("LineBrush"),
    };

    private static Grid Columns(UIElement lead, UIElement middle, UIElement trail)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(lead);
        Grid.SetColumn((FrameworkElement)middle, 1);
        grid.Children.Add(middle);
        Grid.SetColumn((FrameworkElement)trail, 2);
        grid.Children.Add(trail);
        return grid;
    }

    /// <summary>The check on the chosen row, or a small ring while it starts.</summary>
    private static FrameworkElement Trailer(bool check, bool pending) =>
        pending ? new ProgressRing { Width = 14, Height = 14, IsActive = true }
        : check ? new FontIcon { Glyph = "\uE73E", FontSize = 13, Foreground = Primary }
        : new Border();

    private static Button Tile(UIElement content, double height, System.Windows.Input.ICommand command, string name)
    {
        var button = new Button
        {
            Style = Res.Style("ListTile"),
            Content = content, Command = command, Padding = new Thickness(10, 0, 10, 0),
            Margin = new Thickness(2, 0, 2, 0), CornerRadius = new CornerRadius(4),
        };
        if (!double.IsNaN(height)) button.Height = height;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, name);
        return button;
    }

    /// <summary>A command at a flyout's foot. It has its key itself: the window's shortcut table does not hear a key pressed
    /// inside a flyout.</summary>
    private static Button Action(string text, string glyph, string keys, VirtualKey key, System.Windows.Input.ICommand command)
    {
        var icon = new FontIcon { Glyph = glyph, FontSize = 16, Foreground = Res.Brush("InkSoftBrush") };
        var hint = Caption(keys);
        var label = new TextBlock { Text = text, VerticalAlignment = VerticalAlignment.Center };
        var button = Tile(Columns(icon, label, hint), 32, command, text);
        button.KeyboardAccelerators.Add(new KeyboardAccelerator { Modifiers = VirtualKeyModifiers.Control, Key = key });
        button.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;
        return button;
    }

    private static TextBlock Caption(string text) => new()
    {
        Text = text, FontSize = 12, VerticalAlignment = VerticalAlignment.Center,
        Foreground = Res.Brush("InkSecondaryBrush"),
    };

    private static FrameworkElement Padded(FrameworkElement element)
    {
        element.Margin = new Thickness(12, 8, 12, 8);
        return element;
    }

    private static Brush Primary => Res.Brush("TextFillColorPrimaryBrush");
}
