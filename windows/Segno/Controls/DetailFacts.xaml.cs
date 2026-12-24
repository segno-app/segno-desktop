using Segno.WinUI.Pages;
using Segno.WinUI.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Controls;

/// <summary>Details under the picture of an album or artist: label and value a row. Without facts it takes no room. Open or closed
/// holds for every album and artist, also after a restart.</summary>
public sealed partial class DetailFacts : UserControl
{
    public static readonly DependencyProperty FactsProperty = DependencyProperty.Register(nameof(Facts), typeof(object),
        typeof(DetailFacts), new PropertyMetadata(null));

    private const string OpenKey = "details-open";

    public DetailFacts()
    {
        InitializeComponent();
        Details.IsExpanded = IsOpen;
        // A page that Back returns to was made before the last choice.
        Loaded += (_, _) => TakeChoice();
        Details.Expanding += (_, _) => IsOpen = true;
        Details.Collapsed += (_, _) => IsOpen = false;
    }

    /// <summary>At once: the folding belongs to a click.</summary>
    private void TakeChoice()
    {
        if (Details.IsExpanded == IsOpen) return;
        Details.IsExpanded = IsOpen;
        if (VisualTreeHelper.GetChildrenCount(Details) == 0 || VisualTreeHelper.GetChild(Details, 0) is not FrameworkElement root) return;
        foreach (var group in VisualStateManager.GetVisualStateGroups(root)) group.CurrentState?.Storyboard?.SkipToFill();
    }

    private static bool IsOpen
    {
        get => LocalSettings.Get(OpenKey) != "0";
        set => LocalSettings.Set(OpenKey, value ? "1" : "0");
    }

    /// <summary>A list of <see cref="FactRow"/>.</summary>
    public object? Facts { get => GetValue(FactsProperty); set => SetValue(FactsProperty, value); }

    public Visibility Shown(object? facts) =>
        facts is IReadOnlyList<FactRow> { Count: > 0 } ? Visibility.Visible : Visibility.Collapsed;

    public string Genres(object? facts) =>
        (facts as IReadOnlyList<FactRow>)?.Select(fact => fact.Closed).FirstOrDefault(genres => genres is not null) ?? "";

    /// <summary>The genres stand in the head only while the row that has them is hidden.</summary>
    public Visibility Closed(bool open, object? facts) => !open && Genres(facts).Length > 0 ? Visibility.Visible : Visibility.Collapsed;
}
