using Segno.WinUI.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;

namespace Segno.WinUI.Views.Rows;

/// <summary>A date or year over album cards; a letter over the artists list carries a hairline to its right. Both are
/// signposts, so they have the album text colour.</summary>
public sealed partial class HeadingRowView : Grid
{
    private HeadingRow? _row;

    public HeadingRow? Row
    {
        get => _row;
        set
        {
            if (ReferenceEquals(value, _row)) return;
            _row = value;
            Children.Clear();
            ColumnDefinitions.Clear();
            if (value is null) return;
            var title = new TextBlock { Text = value.Title, Style = Res.Style("SectionTitle"), Foreground = Res.Brush("AlbumTextBrush"), VerticalAlignment = VerticalAlignment.Center };
            Children.Add(title);
            if (!value.IsLetter)
            {
                Margin = new Thickness(0, 8, 0, 12);
                return;
            }
            Margin = new Thickness(0, 14, 0, 6);
            ColumnSpacing = 12;
            ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var line = new Rectangle { Height = 1, Fill = Res.Brush("DividerStrokeColorDefaultBrush"), VerticalAlignment = VerticalAlignment.Center };
            SetColumn(line, 1);
            Children.Add(line);
        }
    }
}
