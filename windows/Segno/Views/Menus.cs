using Segno.WinUI.Pages;
using Segno.WinUI.Services;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>Context menus: Fluent MenuFlyouts with icons and shortcut hints.</summary>
public static class Menus
{
    /// <summary>What is left out leads nowhere new: "Show album", which a click on it does (so for playlists and artists too), and on its own artist's page
    /// "Show artist".</summary>
    public static MenuFlyout ForAlbum(AlbumItem album, bool showArtist = true)
    {
        var services = AppServices.Current!;
        var menu = new MenuFlyout();
        AddPlay(menu, album.PlayWords, album.IsPlaying, album.IsBegun, album.Play, album.PlayFromStart);
        menu.Items.Add(Item("Play next", "\uE8A5", () => album.PlayNext.Execute(null)));
        menu.Items.Add(Item("Add to queue", "\uE710", () => album.AddToQueue.Execute(null)));
        menu.Items.Add(new MenuFlyoutSeparator());
        var rating = new MenuFlyoutSubItem { Text = "Rating", Icon = new FontIcon { Glyph = "\uE734" } };
        var current = album.Rating;
        for (var stars = 5; stars >= 0; stars--)
        {
            var value = stars;
            var item = new ToggleMenuFlyoutItem
            {
                Text = stars == 0 ? "No rating" : new string('★', stars),
                IsChecked = current == stars,
            };
            item.Click += (_, _) => services.Music.Rate(album.Id, value, current);
            rating.Items.Add(item);
        }
        menu.Items.Add(rating);
        if (!showArtist || !album.ShowArtist.CanExecute(null)) return menu;
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(Item("Show artist", "\uE77B", () => album.ShowArtist.Execute(null)));
        return menu;
    }

    /// <summary>What is on pauses or goes on; what was begun can also start again.</summary>
    private static void AddPlay(MenuFlyout menu, string words, bool isOn, bool isBegun,
        System.Windows.Input.ICommand play, System.Windows.Input.ICommand fromStart)
    {
        var music = AppServices.Current!.Music;
        if (isOn && music.Plays) menu.Items.Add(Item("Pause", "\uE769", () => music.Press(new Segno.Client.Press.Pause())));
        else menu.Items.Add(Item(words, "\uE768", () => play.Execute(null)));
        if (isBegun) menu.Items.Add(Item("Play from start", "\uE768", () => fromStart.Execute(null)));
    }

    public static MenuFlyout ForPlaylist(PlaylistItem playlist)
    {
        var menu = new MenuFlyout();
        AddPlay(menu, playlist.PlayWords, playlist.Mark is not null, playlist.Mark is not null, playlist.Play, playlist.PlayFromStart);
        menu.Items.Add(Item("Play next", "\uE8A5", () => playlist.PlayNext.Execute(null)));
        menu.Items.Add(Item("Add to queue", "\uE710", () => playlist.AddToQueue.Execute(null)));
        if (playlist.Playlist.ReadOnly) return menu;
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(Item("Delete playlist…", "\uE74D",
            () => _ = DeletePlaylistDialog.ShowAsync(AppServices.Current!, playlist.Playlist, menu.XamlRoot)));
        return menu;
    }

    public static MenuFlyout ForArtist(ArtistItem artist)
    {
        var menu = new MenuFlyout();
        menu.Items.Add(Item("Play", "\uE768", () => artist.Play.Execute(null)));
        if (artist.HasNewest) menu.Items.Add(Item("Play newest", "\uE768", () => artist.PlayNewest.Execute(null)));
        if (artist.HasNewest) menu.Items.Add(Item("Play best rated", "\uE734", () => artist.PlayBest.Execute(null)));
        menu.Items.Add(Item("Shuffle", "\uE8B1", () => artist.Shuffle.Execute(null)));
        menu.Items.Add(Item("Play next", "\uE8A5", () => artist.PlayNext.Execute(null)));
        menu.Items.Add(Item("Add to queue", "\uE710", () => artist.AddToQueue.Execute(null)));
        return menu;
    }

    /// <summary>A song outside the queue (album, playlist, search): play, queue, go to its album or artist.</summary>
    /// <param name="showAlbum">Not on its own album's page.</param>
    public static MenuFlyout ForSong(SongItem song, bool showAlbum)
    {
        var menu = new MenuFlyout();
        menu.Items.Add(Item("Play", "\uE768", () => song.Play.Execute(null)));
        menu.Items.Add(Item("Play next", "\uE8A5", () => song.PlayNext.Execute(null)));
        menu.Items.Add(Item("Add to queue", "\uE710", () => song.AddToQueue.Execute(null)));
        showAlbum &= song.ShowAlbum.CanExecute(null);
        var showArtist = song.ShowArtist.CanExecute(null);
        if (showAlbum || showArtist) menu.Items.Add(new MenuFlyoutSeparator());
        if (showAlbum) menu.Items.Add(Item("Show album", "\uE93C", () => song.ShowAlbum.Execute(null)));
        if (showArtist) menu.Items.Add(Item("Show artist", "\uE77B", () => song.ShowArtist.Execute(null)));
        return menu;
    }

    /// <summary>Several selected songs (SongSelection): queue them in list order.</summary>
    public static MenuFlyout ForSongs(IReadOnlyList<SongItem> songs)
    {
        var menu = new MenuFlyout();
        var count = Formatting.Count(songs.Count, "song", "songs");
        menu.Items.Add(Item($"Play {count} next", "\uE8A5", () => songs[0].PlayNextAll(songs)));
        menu.Items.Add(Item($"Add {count} to queue", "\uE710", () => songs[0].AddAllToQueue(songs)));
        return menu;
    }

    public static MenuFlyoutItem Item(string text, string glyph, Action click, string? hint = null)
    {
        var item = new MenuFlyoutItem { Text = text, Icon = new FontIcon { Glyph = glyph } };
        if (hint is not null) item.KeyboardAcceleratorTextOverride = hint;
        item.Click += (_, _) => click();
        return item;
    }
}
