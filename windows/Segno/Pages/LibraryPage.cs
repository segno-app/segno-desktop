using System.Collections.ObjectModel;
using System.Collections.Specialized;
using Segno.WinUI.Navigation;
using Segno.WinUI.Services;
using Segno.Core;
using Segno.Client;
using DispatcherTimer = Segno.WinUI.Threading.DispatcherTimer;

namespace Segno.WinUI.Pages;

/// <summary>The part every browse page shares: the services, the size it lays out for, a failure line and the refresh
/// when Segno's library changed.</summary>
public abstract class LibraryPage : PageViewModel
{
    /// <summary>Segno's pushes come in bursts (a play sends userdata, a resume point and library.changed): one read after
    /// they settle.</summary>
    private static readonly TimeSpan RefreshDelay = TimeSpan.FromSeconds(1.5);

    /// <summary>Until a failed read is tried again behind what the page shows.</summary>
    private static readonly TimeSpan RetryDelay = TimeSpan.FromSeconds(5);

    private readonly DispatcherTimer _refresh = new() { Interval = RefreshDelay, IsRepeating = false };
    private bool _reading;
    private bool _readAgain;
    private bool _stale;
    private double _width;
    private double _height;
    private string? _failure;

    protected LibraryPage(AppServices services)
    {
        Services = services;
        _refresh.Tick += (_, _) => RefreshIfStale();
    }

    protected AppServices Services { get; }

    public override void Reload() => _ = LoadAsync();

    public override void Reconnected() => _ = LoadAsync(quiet: HasContent && !HasFailure);

    /// <summary>Reads the page. <paramref name="quiet"/>: again, behind what it shows; only what differs changes, and a
    /// failure leaves it as it is.</summary>
    protected virtual async Task LoadAsync(bool quiet = false)
    {
        var token = BeginLoad();
        _reading = true;
        if (!quiet) Failure = null;
        try
        {
            await ReadAsync(quiet, token);
        }
        catch (ReadException error)
        {
            if (token.IsCancellationRequested) return;
            Failed(error, say: !quiet || !HasContent);
            OnFailed();
        }
        finally
        {
            // Else a newer read is on its way.
            if (!token.IsCancellationRequested) _reading = false;
        }
        if (_readAgain && !_reading) RefreshIfStale();
    }

    /// <summary>What the page shows is not whole or not the newest, and the read for it failed.</summary>
    protected void RetrySoon()
    {
        _stale = true;
        _refresh.Stop();
        _refresh.Interval = RetryDelay;
        _refresh.Start();
    }

    /// <summary>Reads and shows. Once <paramref name="token"/> is cancelled, a newer read shows instead; a successful one
    /// clears <see cref="Failure"/>.</summary>
    protected virtual Task ReadAsync(bool quiet, CancellationToken token) => Task.CompletedTask;

    /// <summary>A read has succeeded before: the page shows something.</summary>
    protected virtual bool HasContent => false;

    protected virtual void OnFailed() { }

    /// <summary>Something in the library changed, or may have. Only the page on screen reads again; any other does when it
    /// is shown.</summary>
    public void Outdated()
    {
        _stale = true;
        if (!IsOnScreen) return;
        _refresh.Stop();
        _refresh.Interval = RefreshDelay;
        _refresh.Start();
    }

    protected override void OnShown() => RefreshIfStale();

    private void RefreshIfStale()
    {
        if (!IsOnScreen || !_stale) return;
        _refresh.Stop();
        // A long read would never end if every change began it anew.
        _readAgain = _reading;
        if (_reading) return;
        _ = LoadAsync(quiet: true);
    }

    public override void Detach()
    {
        CancelLoad();
        _refresh.Stop();
    }

    private CancellationTokenSource? _load;

    /// <summary>Cancels the read before and answers the new one's token.</summary>
    protected CancellationToken BeginLoad()
    {
        CancelLoad();
        _stale = _reading = _readAgain = false;
        _load = new CancellationTokenSource();
        return _load.Token;
    }

    protected void CancelLoad() => _load?.Cancel();

    /// <summary>The content layer's padding (compact): 24 at either side.</summary>
    public const double LeftMargin = 24;
    public const double RightMargin = 24;

    public double PageWidth => _width;
    public double PageHeight => _height;

    /// <summary>The width between the margins.</summary>
    public double ContentWidth { get; private set; }

    /// <summary>Set by the view when its size changed; the page decides whether that changes its layout.</summary>
    public void SetSize(double width, double height)
    {
        if (Math.Abs(width - _width) < 0.5 && Math.Abs(height - _height) < 0.5) return;
        _width = width;
        _height = height;
        ContentWidth = Math.Max(200, width - LeftMargin - RightMargin);
        // Every page is this large, so the next detail page is too.
        DetailPicture.Size(width - LeftMargin - RightMargin, height);
        Raise(nameof(PageWidth));
        Raise(nameof(PageHeight));
        Raise(nameof(ContentWidth));
        OnSizeChanged();
    }

    protected virtual void OnSizeChanged() { }

    public string? Failure
    {
        get => _failure;
        protected set
        {
            if (!Set(ref _failure, value)) return;
            Raise(nameof(HasFailure));
            Raise(nameof(IsLoadingFirst));
        }
    }

    /// <summary>The first read is on its way and there is nothing to draw yet: the window shows a ring after 0.5 s.</summary>
    public virtual bool IsLoadingFirst => false;

    /// <summary>The page shows by itself that it loads: no ring.</summary>
    public virtual bool HasPlaceholders => false;
    public bool HasFailure => _failure is not null;

    public ViewModels.RelayCommand ReloadCommand => _reloadCommand ??= new ViewModels.RelayCommand(Reload);
    private ViewModels.RelayCommand? _reloadCommand;

    /// <summary>A read failed. One behind a page that shows something already is not worth a word: the page reads again
    /// soon, or when the connection is back. Only what is gone from the library is said at once.</summary>
    protected void Failed(Exception error, bool say)
    {
        if (say || error is ReadException.Gone) Failure = Describe(error);
        else if (Services.Music.Connection == Connection.Online) RetrySoon();
        else _stale = true;
    }

    protected static string Describe(Exception error) => Words.Of(error);
}

/// <summary>A list that replaces its whole content with one Reset (the grid rebuilds once, not per row).</summary>
public sealed class RowList : ObservableCollection<object>
{
    /// <summary>Replaces only what differs: a row with the same <paramref name="key"/> (what it shows) stays the same row,
    /// so focus, selection and scroll place stay. <paramref name="update"/> gets the kept row and its new one.</summary>
    public void Merge(IReadOnlyList<object> rows, Func<object, string> key, Action<object, object>? update = null)
    {
        if (Count == 0) ReplaceAll(rows);
        else ListMerge.Apply(this, rows, key, update ?? ((_, _) => { }));
    }

    public void ReplaceAll(IEnumerable<object> rows)
    {
        Items.Clear();
        foreach (var row in rows) Items.Add(row);
        OnPropertyChanged(new System.ComponentModel.PropertyChangedEventArgs("Count"));
        OnPropertyChanged(new System.ComponentModel.PropertyChangedEventArgs("Item[]"));
        OnCollectionChanged(new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Reset));
    }
}

/// <summary>A heading in a browse list: a letter, a date or a year (`caps.index`).</summary>
public sealed record HeadingRow(string Title, bool IsLetter);

/// <summary>An album tile with the size it is drawn at (a row of tiles shares one size).</summary>
public sealed record AlbumTile(AlbumItem Item, double Size);

/// <summary>One row of equal album tiles, the gap between them and the card padding (Home, Artist: 8).</summary>
public sealed record AlbumTileRow(IReadOnlyList<AlbumTile> Tiles, double Gap, RowMetrics? Metrics = null);

/// <summary>
/// The tile size and gap of a grid page while its column count stays: when the window is resized, the rows on screen
/// take the new sizes from here instead of the page building every row again (resizing Albums and Artists stays smooth).
/// </summary>
public sealed class RowMetrics
{
    public double Tile { get; private set; }
    public double Gap { get; private set; }
    public event Action? Changed;

    public void Set(double tile, double gap)
    {
        if (tile == Tile && Math.Abs(gap - Gap) < 0.1) return;
        Tile = tile;
        Gap = gap;
        Changed?.Invoke();
    }
}
