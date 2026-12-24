using Segno.WinUI.Views;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Controls;

/// <summary>
/// A thin vertical strip that resizes the column beside it, like the splitters in File Explorer and Outlook: the
/// left-right cursor on hover, a faint line while hovered or dragged. <see cref="Dragged"/> reports how far the
/// pointer moved left (in DIPs) since the press, <see cref="Finished"/> the end of a drag, and a double-click
/// <see cref="Reset"/>.
/// </summary>
public sealed class ResizeGrip : Grid
{
    private readonly Border _line = new()
    {
        Width = 1,
        HorizontalAlignment = HorizontalAlignment.Center,
        Background = Res.Brush("GripBrush"),
        Opacity = 0,
    };
    private double? _pressedAt;

    public event Action<double>? Dragged;
    public event Action? Finished;
    public event Action? Reset;

    public ResizeGrip()
    {
        Width = 8;
        Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        ProtectedCursor = InputSystemCursor.Create(InputSystemCursorShape.SizeWestEast);
        Children.Add(_line);
        AutomationPropertiesSetName();
        PointerEntered += (_, _) => _line.Opacity = 1;
        PointerExited += (_, _) => { if (_pressedAt is null) _line.Opacity = 0; };
        PointerPressed += OnPressed;
        PointerMoved += OnMoved;
        PointerReleased += OnReleased;
        PointerCaptureLost += (_, _) => End();
        DoubleTapped += (_, _) => Reset?.Invoke();
    }

    private void AutomationPropertiesSetName() =>
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(this, "Resize queue");

    private void OnPressed(object sender, PointerRoutedEventArgs e)
    {
        if (!e.GetCurrentPoint(this).Properties.IsLeftButtonPressed) return;
        _pressedAt = e.GetCurrentPoint(null).Position.X;
        CapturePointer(e.Pointer);
        e.Handled = true;
    }

    private void OnMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_pressedAt is not { } start) return;
        Dragged?.Invoke(start - e.GetCurrentPoint(null).Position.X);
        e.Handled = true;
    }

    private void OnReleased(object sender, PointerRoutedEventArgs e)
    {
        ReleasePointerCapture(e.Pointer);
        End();
    }

    private void End()
    {
        if (_pressedAt is null) return;
        _pressedAt = null;
        _line.Opacity = 0;
        Finished?.Invoke();
    }
}
