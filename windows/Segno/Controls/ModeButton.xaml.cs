using Microsoft.UI.Xaml.Controls.Primitives;

namespace Segno.WinUI.Controls;

/// <summary>Shuffle and Repeat: a white sign on a plate of white while it is on. A press only runs the command: Segno says
/// whether it is on.</summary>
public sealed partial class ModeButton : ToggleButton
{
    public ModeButton() => InitializeComponent();

    protected override void OnToggle() { }
}
