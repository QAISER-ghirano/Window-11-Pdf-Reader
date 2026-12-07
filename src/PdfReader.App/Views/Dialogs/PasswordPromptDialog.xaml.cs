using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace PdfReader.App.Views.Dialogs;

public sealed partial class PasswordPromptDialog : ContentDialog
{
    public string EnteredPassword => PasswordInputBox.Password;

    public PasswordPromptDialog(string fileName, bool isRetry, XamlRoot xamlRoot)
    {
        InitializeComponent();
        XamlRoot = xamlRoot;
        PromptMessageText.Text = $"\"{fileName}\" is password-protected. Enter the password to open this document.";
        ErrorText.Visibility = isRetry ? Visibility.Visible : Visibility.Collapsed;
    }
}
