using Segno.WinUI.Views;
using Segno.Client;
using Segno.WinUI.Services;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.ViewModels;

/// <summary>
/// What Settings says about the connection and this build; Copy diagnostics takes it along. Live while the page is open.
/// </summary>
public sealed class StatusViewModel : ViewModelBase, IDisposable
{
    private readonly AppServices _services;
    private readonly PlaybackViewModel _playback;

    public StatusViewModel(AppServices services, PlaybackViewModel playback)
    {
        _services = services;
        _playback = playback;
        Reconnect = new RelayCommand(services.Core.Connect, () => CanReconnect);
        services.Music.ConnectionChanged += OnConnectionChanged;
    }

    private Connection State => _services.Music.Connection;

    public string Connection => State switch
    {
        Client.Connection.Online => "Connected",
        Client.Connection.Connecting => "Connecting…",
        Client.Connection.Reconnecting => "Reconnecting…",
        Client.Connection.SignedOut => "Signed out",
        _ => "Not connected",
    };

    public Brush ConnectionBrush => Res.Brush(State switch
    {
        Client.Connection.Online => "SystemFillColorSuccessBrush",
        Client.Connection.Connecting or Client.Connection.Reconnecting => "SystemFillColorCautionBrush",
        _ => "SystemFillColorCriticalBrush",
    });

    /// <summary>The line under the status while it is not connected.</summary>
    public string? ConnectionDetail => State switch
    {
        Client.Connection.Reconnecting => "The connection to Segno was lost. The app keeps trying.",
        Client.Connection.NoAnswer or Client.Connection.ServerError or Client.Connection.WrongVersion => ShellViewModel.OfflineReason(State),
        _ => null,
    };

    public bool HasConnectionDetail => ConnectionDetail is not null;
    public bool CanReconnect => State is Client.Connection.NoAnswer or Client.Connection.ServerError or Client.Connection.WrongVersion or Client.Connection.Reconnecting;
    public RelayCommand Reconnect { get; }

    /// <summary>Host and port only.</summary>
    public string Server => _services.Account.Host;
    public string ServerName => _services.Account.ServerName;
    public string Account => _services.Account.UserName;

    public string Version => $"{BuildInfo.Version} ({BuildInfo.Configuration})";

    /// <summary>The short hash; Copy diagnostics carries the whole one.</summary>
    public string Commit => BuildInfo.Commit.Length > 12 ? BuildInfo.Commit[..12] : BuildInfo.Commit;

    private string Now => _playback.HasEntry
        ? string.Join(" – ", new[] { _playback.AlbumName, _playback.Title }.Where(part => part.Length > 0))
        : "Nothing";

    public string Diagnostics =>
        $"Segno {Version}\nCommit: {BuildInfo.Commit}\nBuilt: {BuildInfo.Built}\nConnection: {Connection}\n" +
        $"Now: {Now}\nOS: {Environment.OSVersion.VersionString}";

    private void OnConnectionChanged()
    {
        foreach (var name in new[] { nameof(Connection), nameof(ConnectionBrush), nameof(ConnectionDetail), nameof(HasConnectionDetail), nameof(CanReconnect) })
            Raise(name);
        Reconnect.RaiseCanExecuteChanged();
    }

    public void Dispose() => _services.Music.ConnectionChanged -= OnConnectionChanged;
}

/// <summary>The "Can't connect" page.</summary>
public sealed class CantConnectViewModel : ViewModelBase
{
    private string _reason = "";

    public string Reason { get => _reason; set => Set(ref _reason, value); }
}
