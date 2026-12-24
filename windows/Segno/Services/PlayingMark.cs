using Segno.Core;
using Segno.Client;

namespace Segno.WinUI.Services;

/// <summary>The mark of what plays, the same in every view: where the sound is, as a glyph and as a screen reader's words.
/// The speaker is always this PC; music on another device has that device's glyph.</summary>
public sealed record PlayingMark(string Glyph, bool IsHere, string Words)
{
    public static PlayingMark Of(Music music)
    {
        var state = music.Plays ? "Playing" : "Paused";
        if (music.Output is not { } device) return new(music.Plays ? WinUI.Glyph.Volume3 : WinUI.Glyph.Volume0, true, state);
        return new(DeviceGlyphs.For(device.Kind), false, device.Online ? $"{state} on {device.Name}" : $"Paused, {device.Name} is offline");
    }
}

/// <summary>The device that played something: its glyph, and its name for a tooltip and a screen reader.</summary>
public sealed record KnownDevice(string Glyph, string? Name)
{
    /// <summary>Null when Segno does not know the device any more.</summary>
    public static KnownDevice? Of(Writer? by, string own) => by?.Kind is not { } kind ? null
        : new(DeviceGlyphs.For(kind), by.DeviceId == own ? "This PC" : by.DeviceName is { Length: > 0 } name ? name : null);
}

/// <summary>The device glyph for Segno's device kind.</summary>
public static class DeviceGlyphs
{
    public static string For(Kind kind) => kind switch
    {
        Kind.Phone => Glyph.Cellphone,
        Kind.Tablet => Glyph.Tablet,
        Kind.Laptop => Glyph.Laptop,
        Kind.Car => Glyph.Car,
        Kind.Web => Glyph.Globe,
        Kind.Other => Glyph.Speakers,
        _ => Glyph.Desktop,
    };
}
