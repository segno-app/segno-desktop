using Segno.WinUI.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;

namespace Segno.WinUI.Views;

/// <summary>
/// Makes a piece of the library draggable onto the queue:
/// <paramref name="make"/> says what the drag carries when it starts (null: no drag). The drag is in-process
/// (<see cref="AppDrag.Current"/>); the package only holds the title as text.
/// </summary>
public static class DragSources
{
    public static void Make(UIElement element, Func<AppDrag?> make)
    {
        if (element is Button button) StartByHand(button);
        else element.CanDrag = true;
        element.DragStarting += (_, e) =>
        {
            if (make() is not { } drag)
            {
                e.Cancel = true;
                return;
            }
            AppDrag.Current = drag;
            e.Data.SetText(drag.Title);
            e.Data.RequestedOperation = DataPackageOperation.Copy;
            DragPicture.Show(element, drag, e);
        };
        element.DropCompleted += (_, _) => AppDrag.Current = null;
    }

    /// <summary>A button keeps the pointer it was pressed with, so CanDrag never starts a drag on it: past the system's
    /// drag distance the drag is started by hand.</summary>
    public static void StartByHand(Button button)
    {
        Windows.Foundation.Point? pressed = null;
        button.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) =>
        {
            var point = e.GetCurrentPoint(button);
            pressed = point.Properties.IsLeftButtonPressed ? point.Position : null;
        }), true);
        button.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => pressed = null), true);
        button.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler((_, e) =>
        {
            if (pressed is not { } start) return;
            var point = e.GetCurrentPoint(button);
            if (!point.Properties.IsLeftButtonPressed) { pressed = null; return; }
            if (Math.Abs(point.Position.X - start.X) < 4 && Math.Abs(point.Position.Y - start.Y) < 4) return;
            pressed = null;
            button.ReleasePointerCaptures();
            _ = button.StartDragAsync(point);
        }), true);
    }
}
