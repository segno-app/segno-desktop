using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views.Rows;

/// <summary>Picks a browse row's template by its type (RowTemplates.xaml); a row a page draws itself gets an empty one.</summary>
public sealed partial class RowSelector : DataTemplateSelector
{
    protected override DataTemplate SelectTemplateCore(object item) =>
        Application.Current.Resources.TryGetValue("Row." + item.GetType().Name, out var template)
            ? (DataTemplate)template
            : (DataTemplate)Application.Current.Resources["Row.Empty"];

    protected override DataTemplate SelectTemplateCore(object item, DependencyObject container) => SelectTemplateCore(item);
}
