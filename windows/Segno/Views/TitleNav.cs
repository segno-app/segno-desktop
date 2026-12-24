using Segno.WinUI.Navigation;
using Segno.WinUI.Pages;
using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Segno.WinUI.Views;

/// <summary>
/// The sections in the title bar: Home, Artists and Albums, as Windows' selector bar (icons only when narrow). There are
/// no page titles: the selected one says where you are.
/// </summary>
public sealed partial class TitleNav : UserControl
{
    private static readonly (Section Section, string Glyph)[] Sections =
    [
        (Section.Home, "\uE80F"), (Section.Artists, "\uE77B"), (Section.Albums, "\uE93C"),
    ];

    private readonly ShellViewModel _shell;
    private readonly SelectorBar _bar = new() { Padding = new Thickness(0) };
    private bool _compact;
    private bool _wasSelected;

    public TitleNav(ShellViewModel shell)
    {
        _shell = shell;
        Content = _bar;
        VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetName(_bar, "Sections");
        AutomationProperties.SetLandmarkType(_bar, AutomationLandmarkType.Navigation);
        foreach (var (section, glyph) in Sections) _bar.Items.Add(NewItem(section, glyph));
        _bar.SelectionChanged += (_, _) =>
        {
            if (_bar.SelectedItem?.Tag is Section section && section != Lit) _shell.ShowSection(section);
        };
        shell.Navigator.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(Navigator.Current)) Sync();
        };
        shell.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(ShellViewModel.NowPlaying)) Sync();
        };
        Sync();
    }

    /// <summary>The section of the page; none on Now Playing, Search or Settings.</summary>
    private Section? Lit => _shell.NowPlaying ? null : _shell.Navigator.Current?.LitSection;

    private SelectorBarItem NewItem(Section section, string glyph)
    {
        var item = new SelectorBarItem { Text = section.ToString(), Icon = new FontIcon { Glyph = glyph, IsTextScaleFactorEnabled = false }, Tag = section };
        AutomationProperties.SetName(item, section.ToString());
        // The selected one leads from an album or an artist back to its section, which is no change of the selection.
        item.AddHandler(PointerPressedEvent, new PointerEventHandler((_, _) => _wasSelected = _bar.SelectedItem == item), true);
        item.AddHandler(TappedEvent, new TappedEventHandler((_, _) =>
        {
            if (_wasSelected) _shell.ShowSection(section);
        }), true);
        item.AddHandler(KeyDownEvent, new KeyEventHandler((_, e) =>
        {
            if (e.Key is Windows.System.VirtualKey.Enter or Windows.System.VirtualKey.Space && section == Lit) _shell.ShowSection(section);
        }), true);
        return item;
    }

    /// <summary>Icons only, the names as tooltips (a narrow window).</summary>
    public bool Compact
    {
        get => _compact;
        set
        {
            if (_compact == value) return;
            _compact = value;
            foreach (var item in _bar.Items)
            {
                var name = item.Tag.ToString();
                item.Text = value ? "" : name;
                ToolTipService.SetToolTip(item, value ? name : null);
            }
        }
    }

    private void Sync() => _bar.SelectedItem = _bar.Items.FirstOrDefault(item => item.Tag is Section section && section == Lit);
}
