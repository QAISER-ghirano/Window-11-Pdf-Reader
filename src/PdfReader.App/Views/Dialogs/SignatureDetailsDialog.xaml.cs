using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using PdfReader.Core.Models;

namespace PdfReader.App.Views.Dialogs;

public sealed partial class SignatureDetailsDialog : ContentDialog
{
    public SignatureDetailsDialog(
        IReadOnlyList<DigitalSignatureInfo> signatures,
        DocumentPermissions permissions,
        XamlRoot xamlRoot)
    {
        InitializeComponent();
        XamlRoot = xamlRoot;

        PermissionsSummaryText.Text =
            $"Printing: {(permissions.CanPrint ? "Allowed" : "Restricted")} · " +
            $"Copying: {(permissions.CanCopyText ? "Allowed" : "Restricted")} · " +
            $"Annotating: {(permissions.CanAnnotate ? "Allowed" : "Restricted")} · " +
            $"Form filling: {(permissions.CanFillForms ? "Allowed" : "Restricted")}";

        if (signatures.Count == 0)
        {
            NoSignaturesText.Visibility = Visibility.Visible;
            SignaturesRepeater.Visibility = Visibility.Collapsed;
        }
        else
        {
            NoSignaturesText.Visibility = Visibility.Collapsed;
            SignaturesRepeater.ItemsSource = signatures;
        }
    }
}
