using Segno.Client;
using Segno.WinUI.ViewModels;

namespace Segno.WinUI.Navigation;

/// <summary>The title bar's section switch, in the switch order.</summary>
public enum Section { Home, Artists, Albums }

/// <summary>
/// One page of the page column. A page is a derived view model; Views/PageViews makes its view. The
/// navigator keeps the view model on its stack, so a page keeps its data and scroll position.
/// </summary>
public abstract class PageViewModel : ViewModelBase
{
    public abstract string Title { get; }

    /// <summary>The section lit in the switch while this page shows; null (Search, Now Playing) lights none.</summary>
    public Section? LitSection { get; set; }

    /// <summary>The page a section switch shows; choosing the same section again keeps it.</summary>
    public bool IsSectionRoot { get; init; }

    /// <summary>The page's scroll offset, kept by its view so Back restores it.</summary>
    public double ScrollOffset { get; set; }

    /// <summary>What the core should know about the window's colour while this page is in front: its own (Album, Artist,
    /// Playlist), or the playing album's.</summary>
    public Showing Showing { get; private set; } = new Showing.Playing();

    /// <summary>Raised when <see cref="Showing"/> changed while the page may be current.</summary>
    public event Action? ShowingChanged;

    protected void Show(Showing showing)
    {
        if (showing == Showing) return;
        Showing = showing;
        ShowingChanged?.Invoke();
    }

    /// <summary>This is the navigator's current page.</summary>
    public bool IsOnScreen { get; private set; }

    /// <summary>Set by the <see cref="Navigator"/>.</summary>
    public void SetOnScreen(bool value)
    {
        if (IsOnScreen == value) return;
        IsOnScreen = value;
        if (value) OnShown();
        else OnLeft();
    }

    protected virtual void OnShown() { }
    protected virtual void OnLeft() { }

    /// <summary>F5 / Try again: reads the page again, keeping what is shown until the new data is there.</summary>
    public virtual void Reload() { }

    /// <summary>The connection is back: the page on screen reads again and keeps its place.</summary>
    public virtual void Reconnected() => Reload();

    /// <summary>The page left the history for good (see <see cref="Navigator"/>): it lets go of the events it follows.</summary>
    public virtual void Detach() { }
}
