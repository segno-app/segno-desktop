using Segno.Core;
using Segno.WinUI.Threading;
using Windows.Devices.Enumeration;
using Windows.Media.Devices;

namespace Segno.WinUI.Services;

/// <summary>
/// Calls when the sound output in use goes away: headphones that are pulled out, a headset that disconnects
/// (REQ-SND-09). libmpv goes on with the next output then, which may be the loudspeakers, and tells nobody.
/// </summary>
internal sealed class OutputWatch : IDisposable
{
    /// <summary>PKEY_AudioEndpoint_FormFactor, and the name. A driver may change them instead when one output serves both the
    /// loudspeakers and the socket.</summary>
    private const string FormKey = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e} 0", NameKey = "System.ItemNameDisplay";

    private readonly DeviceWatcher _watcher;
    private readonly Action _gone;
    private readonly HashSet<string> _there = [];
    private readonly Dictionary<string, string> _forms = [];
    private string? _inUse;
    private readonly SoundOutputs _outputs = new();
    private bool _disposed;

    private OutputWatch(Action gone)
    {
        _gone = gone;
        _watcher = DeviceInformation.CreateWatcher(MediaDevice.GetAudioRenderSelector(), [FormKey, NameKey]);
        _watcher.Added += OnAdded;
        _watcher.Removed += OnRemoved;
        _watcher.Updated += OnUpdated;
        _watcher.Stopped += OnStopped;
        MediaDevice.DefaultAudioRenderDeviceChanged += OnDefaultChanged;
        _watcher.Start();
    }

    /// <summary>Null where Windows has no media stack, as in <see cref="SystemMediaControls.TryCreate"/>.</summary>
    public static OutputWatch? TryCreate(Action gone)
    {
        try
        {
            return new OutputWatch(gone);
        }
        catch (Exception error)
        {
            Log.Failed("watching the sound outputs", error);
            return null;
        }
    }

    private void OnAdded(DeviceWatcher sender, DeviceInformation output) => Look(() =>
    {
        var id = Key(output.Id);
        _there.Add(id);
        _forms[id] = Form(output.Properties) ?? "output";
        Log.Note($"sound output: {Named(id)} is there");
    });

    private void OnRemoved(DeviceWatcher sender, DeviceInformationUpdate output) => Look(() =>
    {
        var id = Key(output.Id);
        _there.Remove(id);
        Log.Note($"sound output: {Named(id)} is gone");
    });

    private void OnUpdated(DeviceWatcher sender, DeviceInformationUpdate output) => Look(() =>
    {
        var (id, form) = (Key(output.Id), Form(output.Properties));
        if (form is null && !output.Properties.ContainsKey(NameKey)) return;
        var before = Named(id);
        if (form is not null) _forms[id] = form;
        Log.Note($"sound output: {before} is now {Named(id)}{(output.Properties.ContainsKey(NameKey) ? ", with another name" : "")}");
    });

    private void OnDefaultChanged(object sender, DefaultAudioRenderDeviceChangedEventArgs e) => Look(() => { });

    private void OnStopped(DeviceWatcher sender, object e) => Look(() => Log.Note("Windows does not tell about sound outputs any more"));

    private static string Key(string id) => id.ToUpperInvariant();

    /// <summary>For the log, without the output's name, which may be a person's: "headphones 32446DE".</summary>
    private string Named(string? id)
    {
        if (id is null) return "none";
        var form = _forms.GetValueOrDefault(id, "output");
        return id.Split('}') is [.., { Length: >= 7 } number, _, _] ? $"{form} {number[^7..]}" : form;
    }

    private static string? Form(IReadOnlyDictionary<string, object> properties) =>
        !properties.TryGetValue(FormKey, out var form) || form is null ? null : $"{form}" switch
        {
            "1" => "loudspeakers",
            "3" => "headphones",
            "5" => "headset",
            "9" => "screen",
            var other => $"form {other}",
        };

    /// <summary>Windows calls on its own threads.</summary>
    private void Look(Action change) => Dispatcher.UIThread.Post(() =>
    {
        if (_disposed) return;
        change();
        var inUse = InUse();
        if (inUse != _inUse) Log.Note($"sound output: {Named(inUse)} is in use");
        _inUse = inUse;
        if (!_outputs.Lost(inUse, _there, Environment.TickCount64)) return;
        Log.Note("the sound output in use went away");
        _gone();
    });

    private static string? InUse()
    {
        try
        {
            // Empty when there is none.
            return MediaDevice.GetDefaultAudioRenderId(AudioDeviceRole.Default) is { Length: > 0 } id ? Key(id) : null;
        }
        catch (Exception error)
        {
            Log.Failed("reading the sound output in use", error);
            return null;
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        _watcher.Added -= OnAdded;
        _watcher.Removed -= OnRemoved;
        _watcher.Updated -= OnUpdated;
        _watcher.Stopped -= OnStopped;
        MediaDevice.DefaultAudioRenderDeviceChanged -= OnDefaultChanged;
        _watcher.Stop();
    }
}
