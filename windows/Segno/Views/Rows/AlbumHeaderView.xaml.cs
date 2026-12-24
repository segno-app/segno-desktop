using Segno.WinUI.Themes;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views.Rows;

public sealed partial class AlbumHeaderView : UserControl
{
    private bool _showing;

    public AlbumHeaderView()
    {
        InitializeComponent();
        ThemeService.TintStars(Stars);
        // On the value itself, not ValueChanged: UI Automation (a screen reader's "set value") changes the value
        // without that event.
        Stars.RegisterPropertyChangedCallback(RatingControl.ValueProperty, (_, _) => OnRated(Stars));
    }

    public static readonly DependencyProperty PageProperty = DependencyProperty.Register(nameof(Page), typeof(AlbumPageViewModel),
        typeof(AlbumHeaderView), new PropertyMetadata(null, (d, e) => ((AlbumHeaderView)d).Attach(e.OldValue as AlbumPageViewModel)));

    public AlbumPageViewModel? Page { get => (AlbumPageViewModel?)GetValue(PageProperty); set => SetValue(PageProperty, value); }

    private void Attach(AlbumPageViewModel? old)
    {
        if (old is not null) old.PropertyChanged -= OnPageChanged;
        if (Page is { } page) page.PropertyChanged += OnPageChanged;
        Bindings.Update();
        ShowRating();
    }

    private void OnPageChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(AlbumPageViewModel.Rating)) ShowRating();
    }

    private void ShowRating()
    {
        _showing = true;
        Stars.Value = Page is { Rating: > 0 } page ? page.Rating : -1;
        _showing = false;
    }

    private void OnRated(RatingControl sender)
    {
        if (_showing || Page is not { } page) return;
        page.Rating = sender.Value < 0 ? 0 : (int)sender.Value;
    }
}
