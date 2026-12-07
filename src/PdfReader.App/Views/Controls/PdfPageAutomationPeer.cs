using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;

namespace PdfReader.App.Views.Controls;

/// <summary>
/// Exposes PDF page text and interactive structure to Windows Narrator and UI Automation clients.
/// </summary>
public sealed class PdfPageAutomationPeer : FrameworkElementAutomationPeer, IValueProvider
{
    private readonly PdfPageView _owner;

    public PdfPageAutomationPeer(PdfPageView owner) : base(owner)
    {
        _owner = owner;
    }

    protected override AutomationControlType GetAutomationControlTypeCore() =>
        AutomationControlType.Document;

    protected override string GetClassNameCore() => nameof(PdfPageView);

    protected override string GetNameCore() =>
        $"PDF Page {_owner.PageIndex + 1}";

    protected override object? GetPatternCore(PatternInterface patternInterface)
    {
        if (patternInterface == PatternInterface.Value)
        {
            return this;
        }
        return base.GetPatternCore(patternInterface);
    }

    public bool IsReadOnly => true;

    public string Value => _owner.GetAccessiblePageText();

    public void SetValue(string value)
    {
        // Document text surface is read-only to UIA SetValue; form fields expose their own peers.
    }
}
