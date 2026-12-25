using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Controls;

/// <summary>A message that appears by itself. WinUI tells a screen reader about a live region only when the app says that it
/// changed; the text needs an AutomationProperties.LiveSetting.</summary>
public static class LiveText
{
    public static void Announce(TextBlock message) =>
        FrameworkElementAutomationPeer.CreatePeerForElement(message)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
}
