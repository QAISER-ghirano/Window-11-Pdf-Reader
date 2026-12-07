namespace PdfReader.Core.Models;

public enum PdfFormFieldType
{
    Unknown = 0,
    PushButton = 1,
    CheckBox = 2,
    RadioButton = 3,
    ComboBox = 4,
    ListBox = 5,
    TextField = 6,
    Signature = 7
}

public sealed class PdfFormFieldModel
{
    public int PageIndex { get; init; }
    public int AnnotIndex { get; init; }
    public string Name { get; init; } = string.Empty;
    public string? AlternateName { get; init; }
    public PdfFormFieldType FieldType { get; init; }
    public PdfRect Bounds { get; init; }
    public bool IsReadOnly { get; init; }
    public bool IsRequired { get; init; }
    public bool IsMultiline { get; init; }
    public bool IsPassword { get; init; }
    public string Value { get; set; } = string.Empty;
    public bool IsChecked { get; set; }
    public string ExportValue { get; init; } = "Yes";
    public List<string> Options { get; init; } = new();
    public int SelectedOptionIndex { get; set; } = -1;
    public int TabOrder { get; init; }
    public bool IsDirty { get; set; }

    public string AccessibleLabel =>
        !string.IsNullOrWhiteSpace(AlternateName) ? AlternateName :
        !string.IsNullOrWhiteSpace(Name) ? Name :
        FieldType.ToString();
}
