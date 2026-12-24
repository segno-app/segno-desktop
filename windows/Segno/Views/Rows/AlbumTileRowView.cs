using Segno.WinUI.Controls;
using Segno.WinUI.Pages;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views.Rows;

/// <summary>A row of equal album cards; the page decides their size and the gap so the row fills the width. With
/// <see cref="AlbumTileRow.Metrics"/> the row follows a resize in place.</summary>
public sealed partial class AlbumTileRowView : StackPanel
{
    private AlbumTileRow? _row;
    private RowMetrics? _metrics;

    public AlbumTileRowView()
    {
        Orientation = Orientation.Horizontal;
        Loaded += (_, _) => Follow(_row?.Metrics);
        Unloaded += (_, _) => Follow(null);
    }

    public AlbumTileRow? Row
    {
        get => _row;
        set
        {
            if (ReferenceEquals(value, _row)) return;
            _row = value;
            Follow(IsLoaded ? value?.Metrics : null);
            if (value is null)
            {
                Children.Clear();
                return;
            }
            var (tile, gap) = value.Metrics is { Tile: > 0 } m ? (m.Tile, m.Gap) : (value.Tiles[0].Size, value.Gap);
            Spacing = gap;
            // A recycled row keeps its cards and gives them the new albums: building cards is what costs at a new
            // column count, and in scrolling.
            while (Children.Count > value.Tiles.Count) Children.RemoveAt(Children.Count - 1);
            for (var i = 0; i < value.Tiles.Count; i++)
            {
                if (i < Children.Count && Children[i] is AlbumCard card)
                {
                    card.CoverSize = tile;
                    card.Item = value.Tiles[i].Item;
                }
                else Children.Add(new AlbumCard { LargestCover = 150, Item = value.Tiles[i].Item, CoverSize = tile });
            }
        }
    }

    private void Follow(RowMetrics? metrics)
    {
        if (ReferenceEquals(metrics, _metrics)) return;
        if (_metrics is not null) _metrics.Changed -= Apply;
        _metrics = metrics;
        if (_metrics is null) return;
        _metrics.Changed += Apply;
        Apply();
    }

    private void Apply()
    {
        if (_metrics is not { Tile: > 0 } m) return;
        Spacing = m.Gap;
        foreach (var child in Children)
            if (child is AlbumCard card && card.CoverSize != m.Tile) card.CoverSize = m.Tile;
    }
}
