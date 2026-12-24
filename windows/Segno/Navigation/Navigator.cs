using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Navigation;

/// <summary>
/// The page column's history: Back / Forward over page view models. Back keeps the last
/// <see cref="HistoryLimit"/> pages; a page that leaves the history for good (dropped off the end, cleared from Forward
/// by a push, replaced) is detached, unless it is a section root, which the shell keeps for the next switch.
/// </summary>
public enum NavigationMove { Push, Replace, Back, Forward }

public sealed class Navigator : ViewModelBase
{
    public const int HistoryLimit = 50;

    private readonly List<PageViewModel> _back = new();
    private readonly Stack<PageViewModel> _forward = new();
    private PageViewModel? _current;

    public PageViewModel? Current
    {
        get => _current;
        private set
        {
            var left = _current;
            if (!Set(ref _current, value)) return;
            left?.SetOnScreen(false);
            value?.SetOnScreen(true);
            Raise(nameof(LitSection));
            Raise(nameof(CanGoBack));
            Raise(nameof(CanGoForward));
        }
    }

    /// <summary>How the current page was reached, for the page transition.</summary>
    public NavigationMove LastMove { get; private set; }

    /// <summary>The pages of the history that are not on screen.</summary>
    public IEnumerable<PageViewModel> Others => _back.Concat(_forward).Where(page => page != _current);

    public Section? LitSection => _current?.LitSection;
    public bool CanGoBack => _back.Count > 0;
    public bool CanGoForward => _forward.Count > 0;

    /// <summary>Pushes a page; a detail page keeps the section it was reached from lit unless it sets its own.</summary>
    public void Push(PageViewModel page, bool inheritSection = true)
    {
        if (inheritSection && page.LitSection is null) page.LitSection = _current?.LitSection;
        LastMove = NavigationMove.Push;
        var dropped = TakeForward();
        if (_current is not null)
        {
            _back.Add(_current);
            if (_back.Count > HistoryLimit)
            {
                dropped.Add(_back[0]);
                _back.RemoveAt(0);
            }
        }
        Current = page;
        Detach(dropped);
    }

    /// <summary>Puts a page in the current one's place (Previous / Next Album): Back still leads to where the current
    /// page was opened from.</summary>
    public void Replace(PageViewModel page)
    {
        page.LitSection ??= _current?.LitSection;
        LastMove = NavigationMove.Replace;
        var dropped = TakeForward();
        if (_current is not null) dropped.Add(_current);
        Current = page;
        Detach(dropped);
    }

    public void GoBack()
    {
        if (!CanGoBack || _current is null) return;
        _forward.Push(_current);
        LastMove = NavigationMove.Back;
        Current = _back[^1];
        _back.RemoveAt(_back.Count - 1);
    }

    public void GoForward()
    {
        if (!CanGoForward || _current is null) return;
        LastMove = NavigationMove.Forward;
        _back.Add(_current);
        Current = _forward.Pop();
    }

    /// <summary>Takes pages that lead nowhere any more out of the history. When the current one is among them, the page
    /// before it comes.</summary>
    public void Remove(Func<PageViewModel, bool> isGone)
    {
        var dropped = Others.Where(isGone).ToList();
        var forward = _forward.ToList();
        var left = _current is { } current && isGone(current) && _back.Exists(page => !isGone(page)) ? current : null;
        var back = Without(_back, isGone);
        var next = _current;
        if (left is not null)
        {
            dropped.Add(left);
            LastMove = NavigationMove.Back;
            next = back[^1];
        }
        if (back.Count > 0 && back[^1] == next) back.RemoveAt(back.Count - 1);
        forward = Without(forward, isGone);
        if (forward.Count > 0 && forward[0] == next) forward.RemoveAt(0);
        _back.Clear();
        _back.AddRange(back);
        _forward.Clear();
        foreach (var page in Enumerable.Reverse(forward)) _forward.Push(page);
        Current = next;
        Raise(nameof(CanGoBack));
        Raise(nameof(CanGoForward));
        Detach(dropped);
    }

    /// <summary>What is left without those pages. A page that then follows itself is there once.</summary>
    private static List<PageViewModel> Without(List<PageViewModel> pages, Func<PageViewModel, bool> isGone)
    {
        var kept = new List<PageViewModel>();
        foreach (var page in pages.Where(page => !isGone(page)))
            if (kept.LastOrDefault() != page) kept.Add(page);
        return kept;
    }

    /// <summary>The sign-in has ended: no page follows anything any more, so none keeps the window alive.</summary>
    public void End()
    {
        _current?.SetOnScreen(false);
        foreach (var page in Others.Append(_current).OfType<PageViewModel>().Distinct().ToList()) page.Detach();
    }

    private List<PageViewModel> TakeForward()
    {
        var pages = _forward.ToList();
        _forward.Clear();
        return pages;
    }

    /// <summary>Detaches the pages that are nowhere in the history any more (a section root may be in it twice).</summary>
    private void Detach(List<PageViewModel> pages)
    {
        foreach (var page in pages.Distinct())
        {
            if (page.IsSectionRoot || page == _current || _back.Contains(page) || _forward.Contains(page)) continue;
            page.Detach();
        }
    }
}
