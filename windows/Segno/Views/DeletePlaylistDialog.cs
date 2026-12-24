using Segno.Client;
using Segno.WinUI.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>Deletes a playlist after a question: Segno cannot bring it back (REQ-BRW-12).</summary>
public static class DeletePlaylistDialog
{
    public static async Task ShowAsync(AppServices services, Playlist playlist, XamlRoot root)
    {
        var question = new ContentDialog
        {
            Title = $"Delete “{playlist.Name}”?",
            Content = "The playlist disappears on all your devices. Its songs stay in the library.",
            PrimaryButtonText = "Delete",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Close,
        };
        if (await question.ShowOverAsync(root) != ContentDialogResult.Primary) return;
        var shell = services.Shell;
        try
        {
            if (await services.Core.DeletePlaylist(playlist.Id, playlist.Version))
            {
                shell.LeavePlaylist(playlist.Id);
                return;
            }
            // The next try is about what the user sees then.
            shell.ReadAgain();
            shell.Playback.Say("The playlist has changed. Try again.");
        }
        catch (ReadException error)
        {
            Segno.Core.Log.Failed("deleting a playlist", error);
            // Perhaps only the answer was lost. Then Home shows it; the playlist's own page stays as it is.
            shell.ReadAgain();
            shell.Playback.Say("The playlist could not be deleted.");
        }
    }
}
