using System.Collections.ObjectModel;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Pages;

/// <summary>A shelf that pages by whole items with ‹ › (no sideways scrolling). Every page is full: the last one goes back as
/// far as it needs, so it can begin with covers of the page before. An item that stays on screen keeps its view: more columns
/// add covers and leave the others alone.</summary>
public sealed class Shelf<TIn, TOut> : ViewModelBase
{
    private readonly Func<TIn, TOut> _project;
    private IReadOnlyList<TIn> _items = [];
    private int _pageSize = 1;
    private int _first;
    private readonly ObservableCollection<TOut> _visible = [];
    /// <summary>What <see cref="Visible"/> was made from.</summary>
    private readonly List<TIn> _shown = [];

    public Shelf(Func<TIn, TOut> project)
    {
        _project = project;
        Previous = new RelayCommand(() => Go(-1), () => _first > 0);
        Next = new RelayCommand(() => Go(1), () => _first + _pageSize < _items.Count);
    }

    public RelayCommand Previous { get; }
    public RelayCommand Next { get; }
    public IReadOnlyList<TOut> Visible => _visible;

    /// <summary>The page after this one, or the first when this is the last.</summary>
    public IEnumerable<TIn> Upcoming => _items.Skip(_first + _pageSize < _items.Count ? _first + _pageSize : 0).Take(_pageSize);
    public bool HasItems => _items.Count > 0;
    public bool HasPages => _items.Count > _pageSize;

    /// <summary>Items and page size; the page stays where it was as far as it can.</summary>
    public void Set(IReadOnlyList<TIn> items, int pageSize)
    {
        // The same items on the same page: the covers on screen stay (a resize that changes nothing).
        if (ReferenceEquals(items, _items) && Math.Max(1, pageSize) == _pageSize && _visible.Count > 0) return;
        _items = items;
        _pageSize = Math.Max(1, pageSize);
        Go(0);
    }

    private void Go(int step)
    {
        _first = Math.Max(0, Math.Min(_first + step * _pageSize, _items.Count - _pageSize));
        Refresh();
    }

    private void Refresh()
    {
        var page = _items.Skip(_first).Take(_pageSize).ToList();
        for (var i = _shown.Count - 1; i >= 0; i--)
        {
            if (page.Contains(_shown[i])) continue;
            _shown.RemoveAt(i);
            _visible.RemoveAt(i);
        }
        // What is left stands in the page's order already.
        for (var i = 0; i < page.Count; i++)
        {
            if (i < _shown.Count && Equals(_shown[i], page[i])) continue;
            _shown.Insert(i, page[i]);
            _visible.Insert(i, _project(page[i]));
        }
        Raise(nameof(Visible));
        Raise(nameof(HasItems));
        Raise(nameof(HasPages));
        Previous.RaiseCanExecuteChanged();
        Next.RaiseCanExecuteChanged();
    }
}
