using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Controls;

/// <summary>A soft fade over the top of a list that scrolls under a pinned header.</summary>
public sealed partial class TopFade : UserControl
{
    public TopFade()
    {
        InitializeComponent();
        IsHitTestVisible = false;
        VerticalAlignment = VerticalAlignment.Top;
    }
}
