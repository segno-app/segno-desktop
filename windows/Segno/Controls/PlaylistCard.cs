using Segno.WinUI.Pages;
using Segno.WinUI.Services;
using Segno.WinUI.Views;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Controls;

/// <summary>A playlist on Home: a small picture, the name and the number of songs. A click opens it, a click on the picture plays it.</summary>
public sealed partial class PlaylistCard : UserControl
{
    public static readonly DependencyProperty ItemProperty = DependencyProperty.Register(nameof(Item), typeof(PlaylistItem),
        typeof(PlaylistCard), new PropertyMetadata(null, (d, _) => ((PlaylistCard)d).Update()));

    private readonly AlbumCover _cover = new() { Size = 50, PlaceholderGlyph = "\uE90B", HoverOnSelf = true, VerticalAlignment = VerticalAlignment.Center };
    private readonly MarkedName _name = new(new TextBlock { FontSize = 14, Style = (Style)Application.Current.Resources["Strong"] });
    private readonly TextBlock _facts = new() { Style = (Style)Application.Current.Resources["Caption"] };

    public PlaylistCard()
    {
        var lines = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Children = { _name, _facts } };
        Grid.SetColumn(lines, 1);
        Content = new Grid
        {
            Height = 60, ColumnSpacing = 12, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            ColumnDefinitions = { new ColumnDefinition { Width = GridLength.Auto }, new ColumnDefinition() },
            Children = { _cover, lines },
        };
        IsTabStop = true;
        UseSystemFocusVisuals = true;
        Tapped += (_, _) => Item?.Open.Execute(null);
        Following.Playback(this, Mark);
        ContextRequested += OnContextRequested;
        DragSources.Make(this, () =>
        {
            _cover.PointerOut();
            return Item is { } item ? AppDrag.ForPlaylist(item.Playlist.Id, item.Name, item.CoverId) : null;
        });
    }

    public PlaylistItem? Item { get => (PlaylistItem?)GetValue(ItemProperty); set => SetValue(ItemProperty, value); }

    private void Update()
    {
        _cover.CoverId = Item?.CoverId;
        _cover.PlayCommand = Item?.Play;
        _cover.Playlist = Item;
        _name.Name.Text = Item?.Name ?? "";
        _facts.Text = Item?.Facts ?? "";
        Mark();
    }

    private void Mark()
    {
        var mark = Item?.Mark;
        _name.Show(mark, lit: mark is not null);
        AutomationProperties.SetName(this, Item is not { } item ? "" : mark is null ? $"{item.Name}, {item.Facts}" : $"{item.Name}, {item.Facts}, {mark.Words}");
    }

    protected override void OnKeyDown(KeyRoutedEventArgs e)
    {
        if (e.Key is Windows.System.VirtualKey.Enter or Windows.System.VirtualKey.Space)
        {
            Item?.Open.Execute(null);
            e.Handled = true;
            return;
        }
        base.OnKeyDown(e);
    }

    private void OnContextRequested(UIElement sender, ContextRequestedEventArgs e)
    {
        if (Item is not { } item) return;
        if (e.TryGetPosition(this, out var at)) Menus.ForPlaylist(item).ShowAt(this, at);
        else Menus.ForPlaylist(item).ShowAt(this);
        e.Handled = true;
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new CardPeer(this);

    private sealed partial class CardPeer(PlaylistCard card) : FrameworkElementAutomationPeer(card), IInvokeProvider
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Button;

        protected override object? GetPatternCore(PatternInterface pattern) =>
            pattern == PatternInterface.Invoke ? this : base.GetPatternCore(pattern);

        public void Invoke() => card.Item?.Open.Execute(null);
    }
}
