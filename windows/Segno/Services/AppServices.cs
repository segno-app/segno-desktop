using System.Net.NetworkInformation;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Covers;
using Segno.WinUI.Navigation;
using Segno.WinUI.Pages;
using Segno.WinUI.Threading;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Services;

/// <summary>What everything in the window shares while somebody is signed in. The token stays in here.</summary>
public sealed class AppServices
{
    /// <summary>How long the core may take for its last words: its pause, the lease and the plays.</summary>
    private const uint LastWords = 2500;

    /// <summary>Windows gives a program two seconds before it sleeps.</summary>
    private const uint BeforeSleep = 1800;

    private readonly string _token;
    private bool _ended;

    public AppServices(SignedIn account, string token)
    {
        Account = account;
        _token = token;
        var place = new Account(account.Address, account.ServerId, account.UserId, AppPaths.KeptDirectory, AppPaths.CacheDirectory);
        Core = SegnoCore.Start(place, token, ThisComputer.Device, AppPaths.TestSetting("SEGNO_APP_SILENT") is not null, new Updates(Take));
        Music = new Music(Core, account.DeviceId);
        Covers = new CoverLoader(Core);
        Actions = new MusicActions(this);
        Music.Changed += () => _ = Music.LearnStationsAsync();
        NetworkChange.NetworkAvailabilityChanged += OnNetworkAvailabilityChanged;
        NetworkChange.NetworkAddressChanged += OnNetworkAddressChanged;
        Current = this;
    }

    /// <summary>The core's updates come on its own thread.</summary>
    private sealed class Updates(Action<Update> take) : Listener
    {
        public void Update(Update update) => Dispatcher.UIThread.Post(() => take(update));
    }

    private void Take(Update update)
    {
        if (!_ended) Music.Take(update);
    }

    /// <summary>Of the sign-in; null at the sign-in page.</summary>
    public static AppServices? Current { get; private set; }

    /// <summary>The window is done with it. It holds the decoded covers, and through its handlers the window.</summary>
    public void Forget()
    {
        if (Current == this) Current = null;
    }

    public SignedIn Account { get; }
    public SegnoCore Core { get; }
    public Music Music { get; }
    public MusicActions Actions { get; }
    public CoverLoader Covers { get; }

    /// <summary>The media keys and the flyout's media card; set once the shell exists.</summary>
    public SystemMediaControls? MediaControls { get; set; }

    /// <summary>Pauses when the sound output in use goes away; set once the first picture is there.</summary>
    internal OutputWatch? Outputs { get; set; }

    /// <summary>Set by the window's composition once the shell exists.</summary>
    public ShellViewModel Shell { get; set; } = null!;

    private void OnNetworkAvailabilityChanged(object? sender, NetworkAvailabilityEventArgs e)
    {
        if (e.IsAvailable) Dispatcher.UIThread.Post(Woke);
    }

    /// <summary>From cable to Wi-Fi, say: the other network was there all the time.</summary>
    private void OnNetworkAddressChanged(object? sender, EventArgs e) => Dispatcher.UIThread.Post(Woke);

    /// <summary>After a sleep or a network change the connection may be dead without anyone having noticed.</summary>
    public void Woke()
    {
        if (!_ended) Core.Woke();
    }

    /// <summary>Pauses what plays here, and waits until Segno knows.</summary>
    public void Sleep()
    {
        if (!_ended && !Core.Sleep(BeforeSleep)) Log.Note("Segno did not confirm the pause in time");
    }

    /// <summary>Blocks until the core has ended. Plays that Segno has not got stay in its file for the next start.</summary>
    public void End()
    {
        if (_ended) return;
        _ended = true;
        NetworkChange.NetworkAvailabilityChanged -= OnNetworkAvailabilityChanged;
        NetworkChange.NetworkAddressChanged -= OnNetworkAddressChanged;
        if (!Core.Quit(LastWords)) Log.Note("Segno did not confirm the end in time");
    }

    public async Task EndAsync()
    {
        try
        {
            MediaControls?.Dispose();
            MediaControls = null;
            Outputs?.Dispose();
            Outputs = null;
        }
        finally
        {
            // The core has last words for Segno.
            await Task.Run(End);
        }
    }

    /// <summary>Ends the core and revokes the token. False: Segno did not answer, so it may still be valid there.</summary>
    public async Task<bool> SignOutAsync()
    {
        await EndAsync();
        return await SegnoClientFfiMethods.SignOut(Account.Address, _token, ThisComputer.Device);
    }

    // ---- Navigation helpers the pages share ----

    public void Open(PageViewModel page) => Shell.Navigator.Push(page);

    public void OpenAlbum(Album album) =>
        OpenWithCover(album.CoverId, DetailPicture.Max, () => new AlbumPageViewModel(this, album.Id, album.Name, album));

    public void OpenAlbum(string id, string? name = null, string? coverId = null) =>
        OpenWithCover(coverId, DetailPicture.Max, () => new AlbumPageViewModel(this, id, name, coverId: coverId));

    public void OpenArtist(Artist artist) =>
        OpenWithCover(artist.CoverId, DetailPicture.Max, () => new ArtistPageViewModel(this, artist.Id, artist.Name, artist.CoverId, artist.Accent));

    public void OpenArtist(string id, string? name = null) =>
        OpenWithCover(null, DetailPicture.Max, () => new ArtistPageViewModel(this, id, name));

    public void OpenPlaylist(Playlist playlist) =>
        OpenWithCover(playlist.CoverId, DetailPicture.Playlist, () => new PlaylistPageViewModel(this, playlist));

    /// <summary>A cover that is on this computer is read and decoded in less time.</summary>
    private static readonly TimeSpan CoverWait = TimeSpan.FromMilliseconds(80);

    private int _opening;

    /// <summary>Opens a page once its large cover can be drawn, so that it does not turn from blurry to sharp there. One
    /// that takes longer comes when it is ready.</summary>
    private async void OpenWithCover(string? coverId, double width, Func<PageViewModel> page)
    {
        var mine = ++_opening;
        var from = Shell.Navigator.Current;
        if (coverId is not null) await Covers.PrepareAsync(coverId, width, CoverWait);
        // Another page was opened meanwhile, or the sign-in has ended.
        if (mine == _opening && from == Shell.Navigator.Current && !_ended) Open(page());
    }
}
