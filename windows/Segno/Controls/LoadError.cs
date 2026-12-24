using System.Windows.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Controls;

/// <summary>A page that could not be read: the error bar with Try again. The page sets the title and binds the message.</summary>
public sealed partial class LoadError : InfoBar
{
    private readonly Button _retry = new() { Content = "Try again" };

    public LoadError()
    {
        Severity = InfoBarSeverity.Error;
        IsClosable = false;
        ActionButton = _retry;
        // A closed bar keeps its margin.
        Visibility = Visibility.Collapsed;
        RegisterPropertyChangedCallback(IsOpenProperty, (_, _) => Visibility = IsOpen ? Visibility.Visible : Visibility.Collapsed);
    }

    public ICommand Retry { set => _retry.Command = value; }
}
