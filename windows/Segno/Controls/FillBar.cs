using Segno.WinUI.Views;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;

namespace Segno.WinUI.Controls;

/// <summary>
/// A plain filled bar with no thumb (the seek bar and the volume): a 4 px track, the part up to the value in
/// <see cref="Fill"/>. Click or drag anywhere on it to set the value; the arrow keys, Page Up/Down, Home and End work
/// when it has focus. While dragging it shows the dragged place and raises <see cref="Scrubbing"/>; letting go (or a
/// key) raises <see cref="Committed"/>.
/// </summary>
public sealed partial class FillBar : UserControl
{
    public static readonly DependencyProperty ValueProperty = DependencyProperty.Register(nameof(Value), typeof(double),
        typeof(FillBar), new PropertyMetadata(0.0, (d, _) => ((FillBar)d).Layout()));

    public static readonly DependencyProperty MaximumProperty = DependencyProperty.Register(nameof(Maximum), typeof(double),
        typeof(FillBar), new PropertyMetadata(1.0, (d, _) => ((FillBar)d).Layout()));

    public static readonly DependencyProperty FillProperty = DependencyProperty.Register(nameof(Fill), typeof(Brush),
        typeof(FillBar), new PropertyMetadata(null, (d, e) => ((FillBar)d)._fill.Fill = (Brush)e.NewValue));

    private readonly Rectangle _track = new() { Height = 4, RadiusX = 2, RadiusY = 2, VerticalAlignment = VerticalAlignment.Center };
    private readonly Rectangle _fill = new()
    {
        Height = 4, RadiusX = 2, RadiusY = 2, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Left,
    };
    private double? _dragged;

    public FillBar()
    {
        Height = 16;
        IsTabStop = true;
        // Keyboard focus shows a thin ring only (the stock two-tone frame looks like a box around the bar); a click
        // takes focus as pointer focus, which shows none.
        UseSystemFocusVisuals = true;
        FocusVisualPrimaryThickness = new Thickness(1);
        FocusVisualSecondaryThickness = new Thickness(0);
        FocusVisualMargin = new Thickness(-3, 0, -3, 0);
        _track.Fill = Res.Brush("TrackBrush");
        var grid = new Grid { Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent) };
        grid.Children.Add(_track);
        grid.Children.Add(_fill);
        Content = grid;
        SizeChanged += (_, _) => Layout();
        ProtectedCursor = InputSystemCursor.Create(InputSystemCursorShape.Hand);
    }

    public double Value { get => (double)GetValue(ValueProperty); set => SetValue(ValueProperty, value); }
    public double Maximum { get => (double)GetValue(MaximumProperty); set => SetValue(MaximumProperty, value); }
    public Brush? Fill { get => (Brush?)GetValue(FillProperty); set => SetValue(FillProperty, value); }

    /// <summary>The step of the arrow keys; Page Up/Down move ten of them.</summary>
    public double SmallChange { get; set; } = 5;

    /// <summary>The place while the pointer drags; null when the drag ends.</summary>
    public event Action<double?>? Scrubbing;

    /// <summary>The place chosen: the pointer let go, or a key moved it.</summary>
    public event Action<double>? Committed;

    private double Shown => _dragged ?? Value;

    private void Layout()
    {
        var width = ActualWidth;
        var fraction = Maximum > 0 ? Math.Clamp(Shown / Maximum, 0, 1) : 0;
        _fill.Width = Math.Max(0, width * fraction);
    }

    private double At(PointerRoutedEventArgs e) =>
        ActualWidth > 0 ? Math.Clamp(e.GetCurrentPoint(this).Position.X / ActualWidth, 0, 1) * Maximum : 0;

    protected override void OnPointerPressed(PointerRoutedEventArgs e)
    {
        if (Maximum <= 0 || !e.GetCurrentPoint(this).Properties.IsLeftButtonPressed) return;
        Focus(FocusState.Pointer);
        CapturePointer(e.Pointer);
        Drag(At(e));
        e.Handled = true;
    }

    protected override void OnPointerMoved(PointerRoutedEventArgs e)
    {
        if (_dragged is null) return;
        Drag(At(e));
        e.Handled = true;
    }

    protected override void OnPointerReleased(PointerRoutedEventArgs e)
    {
        if (_dragged is not { } place) return;
        // End first: releasing the capture raises PointerCaptureLost at once, which must not seek a second time.
        End(place);
        ReleasePointerCapture(e.Pointer);
        e.Handled = true;
    }

    protected override void OnPointerCaptureLost(PointerRoutedEventArgs e)
    {
        if (_dragged is { } place) End(place);
    }

    private void Drag(double place)
    {
        _dragged = place;
        Layout();
        Scrubbing?.Invoke(place);
    }

    private void End(double place)
    {
        _dragged = null;
        Scrubbing?.Invoke(null);
        Committed?.Invoke(place);
        Layout();
    }

    protected override void OnKeyDown(KeyRoutedEventArgs e)
    {
        double? place = e.Key switch
        {
            VirtualKey.Left or VirtualKey.Down => Value - SmallChange,
            VirtualKey.Right or VirtualKey.Up => Value + SmallChange,
            VirtualKey.PageDown => Value - SmallChange * 10,
            VirtualKey.PageUp => Value + SmallChange * 10,
            VirtualKey.Home => 0,
            VirtualKey.End => Maximum,
            _ => null,
        };
        if (place is not { } value || Maximum <= 0) return;
        Committed?.Invoke(Math.Clamp(value, 0, Maximum));
        e.Handled = true;
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new FillBarPeer(this);

    private sealed partial class FillBarPeer(FillBar owner) : FrameworkElementAutomationPeer(owner), IRangeValueProvider
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Slider;
        protected override object GetPatternCore(PatternInterface pattern) =>
            pattern == PatternInterface.RangeValue ? this : base.GetPatternCore(pattern);
        public bool IsReadOnly => !owner.IsEnabled;
        public double LargeChange => owner.SmallChange * 10;
        public double Maximum => owner.Maximum;
        public double Minimum => 0;
        public double SmallChange => owner.SmallChange;
        public double Value => owner.Value;
        public void SetValue(double value)
        {
            if (owner.IsEnabled) owner.Committed?.Invoke(Math.Clamp(value, 0, owner.Maximum));
        }
    }
}
