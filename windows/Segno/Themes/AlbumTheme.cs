using Windows.UI;

namespace Segno.WinUI.Themes;

/// <summary>One album's palette from Segno (contract §6.7): the only source of colour besides the brand fallback.</summary>
public sealed record AlbumTheme(Color Raw, Color Text, Color OnAccent, Color BackdropColor, double BackdropStrength)
{
    /// <summary>Brand fallback, used with nothing playing (GET /server accents.fallback).</summary>
    public static AlbumTheme Brand { get; } = new(
        Colour.Parse("#47949C"), Colour.Parse("#68BEC7"), Colour.Parse("#0B0D0F"), Colour.Parse("#3A7B82"), 1.0);
}
