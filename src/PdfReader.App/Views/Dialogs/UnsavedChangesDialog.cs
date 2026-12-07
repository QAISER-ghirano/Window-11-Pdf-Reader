using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace PdfReader.App.Views.Dialogs;

public enum UnsavedChangesChoice
{
    Save,
    Discard,
    Cancel
}

public static class UnsavedChangesDialog
{
    public static async Task<UnsavedChangesChoice> ShowAsync(string documentName, XamlRoot xamlRoot)
    {
        var dialog = new ContentDialog
        {
            Title = "Save changes?",
            Content = $"\"{documentName}\" has unsaved annotations, form edits, or page rotations. Do you want to save before closing?",
            PrimaryButtonText = "Save",
            SecondaryButtonText = "Don't save",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = xamlRoot
        };

        ContentDialogResult result = await dialog.ShowAsync();
        return result switch
        {
            ContentDialogResult.Primary => UnsavedChangesChoice.Save,
            ContentDialogResult.Secondary => UnsavedChangesChoice.Discard,
            _ => UnsavedChangesChoice.Cancel
        };
    }
}
