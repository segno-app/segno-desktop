using Segno.WinUI.Services;
using Segno.WinUI.Views;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Segno.WinUI.Controls;

/// <summary>A name in a list, with the playing mark before it while it plays.</summary>
public sealed partial class MarkedName : Grid
{
    private readonly FontIcon _mark = NewMark();

    public MarkedName(TextBlock name)
    {
        Name = name;
        name.TextTrimming = TextTrimming.CharacterEllipsis;
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _mark.Margin = new Thickness(0, 0, 6, 0);
        _mark.Visibility = Visibility.Collapsed;
        SetColumn(name, 1);
        Children.Add(_mark);
        Children.Add(name);
    }

    public new TextBlock Name { get; }

    /// <param name="lit">The name in the album text colour.</param>
    public void Show(PlayingMark? mark, bool lit)
    {
        _mark.Visibility = mark is null ? Visibility.Collapsed : Visibility.Visible;
        if (mark is not null) Draw(_mark, mark);
        Name.Foreground = Res.Brush(lit ? "AlbumTextBrush" : "TextFillColorPrimaryBrush");
    }

    public static FontIcon NewMark() => new() { FontSize = 12, VerticalAlignment = VerticalAlignment.Center };

    public static void Draw(FontIcon icon, PlayingMark mark)
    {
        icon.Glyph = mark.Glyph;
        icon.Foreground = Fill(mark.IsHere);
    }

    /// <summary>This PC's mark in the album text colour, another device's in the second ink.</summary>
    public static Brush Fill(bool here) => Res.Brush(here ? "AlbumTextBrush" : "TextFillColorSecondaryBrush");
}
