using Segno.WinUI.Navigation;
using Segno.WinUI.Services;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Pages;

/// <summary>Settings: the Mac's status window as a page — server, this device, playback, about.</summary>
public sealed class SettingsPageViewModel : PageViewModel
{
    public SettingsPageViewModel(AppServices services, PlaybackViewModel playback)
    {
        Services = services;
        Status = new StatusViewModel(services, playback);
    }

    public AppServices Services { get; }
    public StatusViewModel Status { get; }
    public override string Title => "Settings";

    public override void Detach() => Status.Dispose();
}
