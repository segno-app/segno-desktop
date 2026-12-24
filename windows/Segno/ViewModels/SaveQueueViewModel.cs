using System.Globalization;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Services;

namespace Segno.WinUI.ViewModels;

/// <summary>
/// Save Queue as Playlist: Segno saves the live queue as a new playlist under a name; the dialog asks only
/// for the name. A failure stays in the dialog, and Save can be pressed again.
/// </summary>
public sealed class SaveQueueViewModel : ViewModelBase
{
    private readonly AppServices _services;
    private readonly string _queueId;
    private string _name;
    private bool _saving;
    private string? _failure;

    private SaveQueueViewModel(AppServices services, string queueId, IReadOnlyList<QueueEntry> queue)
    {
        _services = services;
        _queueId = queueId;
        _name = DefaultName(queue, DateTime.Now);
        var albums = queue.Select(entry => entry.AlbumId).Where(id => id is not null).Distinct().Count();
        Summary = Formatting.Facts(
            albums > 0 ? Formatting.Count(albums, "album", "albums") : "",
            Formatting.Count(queue.Count, "song", "songs"),
            Formatting.Collection(queue.Sum(entry => entry.DurationMs)));
        Save = new RelayCommand(() => _ = SaveAsync(), () => CanSave);
    }

    /// <summary>The dialog for the live queue; null while nothing is queued.</summary>
    public static SaveQueueViewModel? For(AppServices services) =>
        services.Music is { Queue.Id: { } id, Entries: { Count: > 0 } queue } ? new SaveQueueViewModel(services, id, queue) : null;

    /// <summary>The queue's albums: "A", "A, B" or "A + 3 more"; without any, the day.</summary>
    private static string DefaultName(IReadOnlyList<QueueEntry> queue, DateTime now)
    {
        var names = queue.Select(entry => entry.Song?.AlbumName).Where(name => !string.IsNullOrEmpty(name)).Distinct().ToList();
        return names.Count switch
        {
            0 => $"Queue {now.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture)}",
            1 or 2 => string.Join(", ", names),
            _ => $"{names[0]} + {names.Count - 1} more",
        };
    }

    /// <summary>"2 albums · 26 songs · 2h 0m".</summary>
    public string Summary { get; }

    public string Name
    {
        get => _name;
        set
        {
            if (Set(ref _name, value)) Save.RaiseCanExecuteChanged();
        }
    }

    public bool IsSaving
    {
        get => _saving;
        private set
        {
            if (!Set(ref _saving, value)) return;
            Raise(nameof(IsIdle));
            Save.RaiseCanExecuteChanged();
        }
    }

    public bool IsIdle => !_saving;

    /// <summary>Why the save failed.</summary>
    public string? Failure
    {
        get => _failure;
        private set
        {
            if (Set(ref _failure, value)) Raise(nameof(HasFailure));
        }
    }

    public bool HasFailure => _failure is not null;

    public bool CanSave => Name.Trim().Length > 0 && !_saving;

    public RelayCommand Save { get; }

    /// <summary>Raised once Segno saved the playlist: the dialog closes.</summary>
    public event Action? Saved;

    private async Task SaveAsync()
    {
        if (!CanSave) return;
        IsSaving = true;
        Failure = null;
        try
        {
            await _services.Core.SaveQueue(Name.Trim(), _queueId);
            Saved?.Invoke();
        }
        catch (ReadException error)
        {
            Failure = Words.Of(error);
        }
        finally
        {
            IsSaving = false;
        }
    }
}
