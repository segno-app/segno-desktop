using Segno.WinUI.Themes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>
/// The name of the cover under the pointer, in a line beside its shelf's heading. It follows once nothing has changed for
/// 150 ms, so it comes together with ▶ and does not blink between two covers; it fades in and out, and from one cover to the
/// next only the words change. The keyboard's cover is named at once.
/// </summary>
public sealed class HoverName
{
    private readonly TextBlock _line;
    private readonly DispatcherTimer _rest = new() { Interval = TimeSpan.FromMilliseconds(150) };
    private object? _cover;
    private string _words = "";

    public HoverName(TextBlock line)
    {
        _line = line;
        _line.Opacity = 0;
        _rest.Tick += (_, _) => Show();
    }

    /// <summary>The pointer or the keyboard is on this cover.</summary>
    public void Enter(object cover, string words, bool atOnce)
    {
        (_cover, _words) = (cover, words);
        if (atOnce) Show();
        else Wait();
    }

    public void Leave(object cover)
    {
        // Another cover may have come first.
        if (!ReferenceEquals(cover, _cover)) return;
        _cover = null;
        Wait();
    }

    private void Wait()
    {
        _rest.Stop();
        _rest.Start();
    }

    private void Show()
    {
        _rest.Stop();
        _line.OpacityTransition = AlbumTint.Animates ? new ScalarTransition { Duration = TimeSpan.FromMilliseconds(120) } : null;
        // Going, it keeps its words while it fades.
        if (_cover is not null) _line.Text = _words;
        _line.Opacity = _cover is null ? 0 : 1;
    }
}
