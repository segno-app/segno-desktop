using Segno.WinUI.Pages;
using Segno.WinUI.Services;
using Segno.WinUI.Views;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Segno.WinUI.Controls;

public sealed partial class AlbumCard : UserControl
{
    public static readonly DependencyProperty ItemProperty = DependencyProperty.Register(nameof(Item), typeof(AlbumItem),
        typeof(AlbumCard), new PropertyMetadata(null, (d, _) => ((AlbumCard)d).Update()));

    public static readonly DependencyProperty CoverSizeProperty = DependencyProperty.Register(nameof(CoverSize), typeof(double),
        typeof(AlbumCard), new PropertyMetadata(112.0, (d, _) => ((AlbumCard)d).UpdateSize()));

    public static readonly DependencyProperty ShowTextProperty = DependencyProperty.Register(nameof(ShowText), typeof(bool),
        typeof(AlbumCard), new PropertyMetadata(true, (d, _) => ((AlbumCard)d).Update()));

    public static readonly DependencyProperty ShowYearProperty = DependencyProperty.Register(nameof(ShowYear), typeof(bool),
        typeof(AlbumCard), new PropertyMetadata(true, (d, _) => ((AlbumCard)d).Update()));

    private bool _isOver;

    public AlbumCard()
    {
        InitializeComponent();
        UpdateSize();
        IsTabStop = true;
        UseSystemFocusVisuals = true;
        Unloaded += (_, _) => PointerGone();
        GotFocus += (_, _) => { if (FocusState == FocusState.Keyboard) Hovered?.Invoke(this, true, true); };
        LostFocus += (_, _) => { if (!_isOver) Hovered?.Invoke(this, false, true); };
        // Drag an album onto the queue.
        Views.DragSources.Make(this, () =>
        {
            if (Item is not { } item) return null;
            CoverBox.PointerOut();
            return AppDrag.ForAlbum(item);
        });
    }

    public AlbumItem? Item { get => (AlbumItem?)GetValue(ItemProperty); set => SetValue(ItemProperty, value); }
    public double CoverSize { get => (double)GetValue(CoverSizeProperty); set => SetValue(CoverSizeProperty, value); }

    /// <summary>How wide the cover gets where the card stands (<see cref="CoverImage.Largest"/>).</summary>
    public double LargestCover { get => CoverBox.Image.Largest; set => CoverBox.Image.Largest = value; }

    public bool ShowRating { get => CoverBox.ShowRating; set => CoverBox.ShowRating = value; }

    public bool ShowText { get => (bool)GetValue(ShowTextProperty); set => SetValue(ShowTextProperty, value); }

    /// <summary>The year in the line under the name ("New in library" shows the artist only).</summary>
    public bool ShowYear { get => (bool)GetValue(ShowYearProperty); set => SetValue(ShowYearProperty, value); }

    /// <summary>The pointer or the keyboard came or went; the last is whether it was the keyboard (the name beside a shelf's
    /// heading on Home).</summary>
    public event Action<AlbumCard, bool, bool>? Hovered;

    private bool IsNamed => _isOver || FocusState == FocusState.Keyboard;

    private void Update()
    {
        var item = Item;
        // The same item may have changed (its rating, what plays): then the cover does not notice by itself.
        if (CoverBox.Item == item) CoverBox.Refresh();
        else CoverBox.Item = item;
        NameText.Visibility = SubText.Visibility = ShowText ? Visibility.Visible : Visibility.Collapsed;
        NameText.Text = item?.Name ?? "";
        SubText.Text = item is null ? "" : ShowYear ? item.Subtitle : item.ArtistName;
        // Another album under a resting pointer: its shelf was turned or read again.
        if (IsNamed) Hovered?.Invoke(this, item is not null, true);
    }

    /// <summary>Only the size: a window being resized sends every card on screen through here at each step.</summary>
    private void UpdateSize() => CoverBox.Size = NameText.Width = SubText.Width = CoverSize;

    private void OnPointerEntered(object sender, PointerRoutedEventArgs e)
    {
        CoverBox.PointerIn();
        _isOver = true;
        Hovered?.Invoke(this, true, false);
    }

    private void OnPointerExited(object sender, PointerRoutedEventArgs e) => PointerGone();

    /// <summary>Also when the page goes away under the pointer: nothing says then that it left.</summary>
    private void PointerGone()
    {
        if (!_isOver) return;
        _isOver = false;
        CoverBox.PointerOut();
        Hovered?.Invoke(this, false, false);
    }

    /// <summary>A click takes a moment until it is released: the album page's cover is read meanwhile.</summary>
    protected override void OnPointerPressed(PointerRoutedEventArgs e)
    {
        base.OnPointerPressed(e);
        if (Item?.CoverId is not { } cover || !e.GetCurrentPoint(this).Properties.IsLeftButtonPressed) return;
        _ = AppServices.Current?.Covers.PrepareAsync(cover, DetailPicture.Max, TimeSpan.Zero);
    }

    /// <summary>Screen readers and UI Automation see the card as a button named after the album; Invoke opens it.</summary>
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() => new CardPeer(this);

    protected override void OnKeyDown(KeyRoutedEventArgs e)
    {
        if (e.Key is Windows.System.VirtualKey.Enter or Windows.System.VirtualKey.Space && Item is { } item)
        {
            OpenWithFlight();
            e.Handled = true;
            return;
        }
        base.OnKeyDown(e);
    }

    private sealed partial class CardPeer(AlbumCard card) : Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(card),
        Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider
    {
        protected override Microsoft.UI.Xaml.Automation.Peers.AutomationControlType GetAutomationControlTypeCore() =>
            Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Button;

        protected override string GetNameCore() => card.Item is { } item
            ? string.Join(", ", new[] { item.Name, item.Subtitle, item.HasRating ? Formatting.Count(item.Rating, "star", "stars") : null, item.Mark?.Words, item.UnfinishedWords }.Where(part => !string.IsNullOrEmpty(part)))
            : "";

        protected override object? GetPatternCore(Microsoft.UI.Xaml.Automation.Peers.PatternInterface pattern) =>
            pattern == Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Invoke ? this : base.GetPatternCore(pattern);

        public void Invoke() => card.OpenWithFlight();
    }

    private void OnTapped(object sender, TappedRoutedEventArgs e) => OpenWithFlight();

    /// <summary>Opens the album; its cover flies to the album page.</summary>
    private void OpenWithFlight()
    {
        if (Item is not { } item) return;
        Segno.WinUI.Views.PageTransitions.PrepareCover(CoverBox.Image);
        item.Open.Execute(null);
    }

    private void OnDoubleTapped(object sender, DoubleTappedRoutedEventArgs e) => Item?.Play.Execute(null);

    private void OnContextRequested(UIElement sender, ContextRequestedEventArgs e)
    {
        if (Item is not { } item) return;
        if (e.TryGetPosition(this, out var at)) Menus.ForAlbum(item).ShowAt(this, at);
        else Menus.ForAlbum(item).ShowAt(this);
        e.Handled = true;
    }
}
