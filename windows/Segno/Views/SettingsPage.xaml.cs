using Segno.WinUI.Pages;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace Segno.WinUI.Views;

/// <summary>
/// Settings: server and this device, playback, about. What the app does not let one choose (the device's
/// name) is shown as it is, not as a control that changes nothing.
/// </summary>
public sealed partial class SettingsPage : UserControl
{
    public SettingsPage(SettingsPageViewModel page)
    {
        Page = page;
        Status = page.Status;
        InitializeComponent();
        Scroller.SizeChanged += (_, e) => PlaceColumn(e.NewSize.Width);
        // The view is kept for Back (PageViews): it follows only while it is shown, and catches up when it comes back.
        Loaded += (_, _) =>
        {
            Unsubscribe();
            Status.PropertyChanged += OnStatusChanged;
            Bindings.Update();
        };
        Unloaded += (_, _) => Unsubscribe();
    }

    private void Unsubscribe()
    {
        Status.PropertyChanged -= OnStatusChanged;
    }

    private void OnStatusChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(StatusViewModel.Connection)) Bindings.Update();
    }

    /// <summary>The column: the window's width up to 1048 (1000 of cards and the margins), centred beyond that. Placed
    /// from the viewport's width, not by centring alignment, which can centre it in a stale, wider slot after a resize.</summary>
    private void PlaceColumn(double viewport)
    {
        const double Max = 1048;
        Column.Width = Math.Min(Max, viewport);
        Column.Margin = new Thickness(Math.Max(0, Math.Floor((viewport - Max) / 2)), 0, 0, 0);
    }

    public SettingsPageViewModel Page { get; }
    public StatusViewModel Status { get; }

    /// <summary>"Music at home · Connected · signed in as alice".</summary>
    public string ServerLine => $"{Status.ServerName} · {Status.Connection} · signed in as {Status.Account}";

    /// <summary>"Desktop · STUDY-PC": the kind and name Segno shows in Play on.</summary>
    public string DeviceLine => $"{ThisComputer.Kind} · {ThisComputer.Device.Name}";

    public string AboutTitle => $"Segno {Status.Version}";

    public string AboutLine => Formatting.Facts("Windows App SDK", $".NET {Environment.Version.ToString(2)}",
        SegnoClientFfiMethods.LibmpvVersion() is { } libmpv ? $"libmpv {libmpv}" : "", $"commit {Status.Commit}");

    public string Copyright => BuildInfo.Copyright;

    private async void OnSignOut(object sender, RoutedEventArgs e)
    {
        var question = new ContentDialog
        {
            Title = "Sign out?",
            Content = "Music on this computer stops. You need your password to sign in again.",
            PrimaryButtonText = "Sign out",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Close,
        };
        if (await question.ShowOverAsync(XamlRoot) == ContentDialogResult.Primary) Page.Services.Shell.SignOut();
    }

    private void OnCopy(object sender, RoutedEventArgs e)
    {
        var package = new DataPackage();
        package.SetText(Status.Diagnostics);
        Clipboard.SetContent(package);
        CopyButton.Content = "Copied";
    }
}
