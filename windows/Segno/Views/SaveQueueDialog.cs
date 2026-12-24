using Segno.WinUI.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Segno.WinUI.Views;

/// <summary>
/// Save queue as playlist: title, "2 albums · 26 songs · 2h 4m", the name (selected, ready to type over),
/// Save and Cancel. Segno saves the live queue; a failure stays in the dialog with Segno's reason.
/// </summary>
public static class SaveQueueDialog
{
    public static async Task ShowAsync(SaveQueueViewModel model, XamlRoot root)
    {
        var name = new TextBox { Text = model.Name, Header = "Name", Margin = new Thickness(0, 18, 0, 0) };
        var failure = new InfoBar { Severity = InfoBarSeverity.Error, Title = "Couldn't save playlist", IsClosable = false, Margin = new Thickness(0, 14, 0, 0) };
        var content = new StackPanel { Width = 400 };
        content.Children.Add(new TextBlock { Text = model.Summary, Foreground = Res.Brush("TextFillColorSecondaryBrush") });
        content.Children.Add(name);
        content.Children.Add(failure);

        var dialog = new ContentDialog
        {
            Title = "Save queue as playlist",
            Content = content,
            PrimaryButtonText = "Save",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            RequestedTheme = ElementTheme.Dark,
        };
        name.TextChanged += (_, _) =>
        {
            model.Name = name.Text;
            dialog.IsPrimaryButtonEnabled = model.CanSave;
        };
        name.Loaded += (_, _) => { name.Focus(FocusState.Programmatic); name.SelectAll(); };
        model.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(SaveQueueViewModel.Failure))
            {
                failure.Message = model.Failure ?? "";
                failure.IsOpen = model.HasFailure;
            }
            if (e.PropertyName is nameof(SaveQueueViewModel.IsSaving))
            {
                dialog.IsPrimaryButtonEnabled = model.CanSave;
                name.IsEnabled = model.IsIdle;
            }
        };
        model.Saved += () => dialog.Hide();
        // Save keeps the dialog open until Segno answers; Saved closes it.
        dialog.PrimaryButtonClick += (_, args) =>
        {
            args.Cancel = true;
            model.Save.Execute(null);
        };
        await dialog.ShowOverAsync(root);
    }
}
