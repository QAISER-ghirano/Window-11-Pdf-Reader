namespace PdfReader.Core.Pdfium;

public enum FpdfError : uint
{
    Success = 0,
    Unknown = 1,
    File = 2,
    Format = 3,
    Password = 4,
    Security = 5,
    Page = 6
}

[Flags]
public enum FpdfRenderFlags
{
    None = 0,
    Annot = 0x01,
    LcdText = 0x02,
    NoNativeText = 0x04,
    Grayscale = 0x08,
    DebugInfo = 0x80,
    NoCatch = 0x100,
    LimitImageCache = 0x200,
    ForceHalftone = 0x400,
    Printing = 0x800,
    DisableAaText = 0x1000,
    DisableAaImage = 0x2000,
    DisableAaPath = 0x4000,
    ReverseByteOrder = 0x10
}

public enum FpdfBitmapFormat
{
    Unknown = 0,
    Gray = 1,
    Bgr = 2,
    Bgrx = 3,
    Bgra = 4
}

public enum FpdfAnnotSubtype
{
    Unknown = 0,
    Text = 1,
    Link = 2,
    FreeText = 3,
    Line = 4,
    Square = 5,
    Circle = 6,
    Polygon = 7,
    Polyline = 8,
    Highlight = 9,
    Underline = 10,
    Squiggly = 11,
    Strikeout = 12,
    Stamp = 13,
    Caret = 14,
    Ink = 15,
    Popup = 16,
    FileAttachment = 17,
    Sound = 18,
    Movie = 19,
    Widget = 20,
    Screen = 21,
    PrinterMark = 22,
    TrapNet = 23,
    Watermark = 24,
    ThreeD = 25,
    RichMedia = 26,
    XfaWidget = 27,
    Redact = 28
}

public enum FpdfAnnotColorType
{
    Color = 0,
    InteriorColor = 1
}

public enum FpdfAnnotAppearanceMode
{
    Normal = 0,
    Rollover = 1,
    Down = 2
}

[Flags]
public enum FpdfAnnotFlags
{
    None = 0,
    Invisible = 1 << 0,
    Hidden = 1 << 1,
    Print = 1 << 2,
    NoZoom = 1 << 3,
    NoRotate = 1 << 4,
    NoView = 1 << 5,
    ReadOnly = 1 << 6,
    Locked = 1 << 7,
    ToggleNoView = 1 << 8
}

public enum FpdfFormFieldTypeNative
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

[Flags]
public enum FpdfFormFieldFlagsNative
{
    None = 0,
    ReadOnly = 1 << 0,
    Required = 1 << 1,
    NoExport = 1 << 2,
    TextMultiline = 1 << 12,
    TextPassword = 1 << 13,
    ChoiceCombo = 1 << 17,
    ChoiceEdit = 1 << 18,
    ChoiceMultiSelect = 1 << 21
}

[Flags]
public enum FpdfSearchFlags : uint
{
    None = 0,
    MatchCase = 0x00000001,
    MatchWholeWord = 0x00000002,
    Consecutive = 0x00000004
}

public enum FpdfSaveFlags : uint
{
    None = 0,
    Incremental = 1 << 0,
    NoIncremental = 1 << 1,
    RemoveSecurity = 1 << 2,
    SubsetNewFonts = 1 << 3
}

public enum FpdfActionType : uint
{
    Unsupported = 0,
    GoTo = 1,
    RemoteGoTo = 2,
    Uri = 3,
    Launch = 4,
    EmbeddedGoTo = 5
}

public enum FpdfFormModifierFlags : int
{
    None = 0,
    ShiftKey = 1 << 0,
    ControlKey = 1 << 1,
    AltKey = 1 << 2
}
