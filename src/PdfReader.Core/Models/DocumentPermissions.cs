namespace PdfReader.Core.Models;

public sealed record DocumentPermissions(
    bool CanPrint,
    bool CanPrintHighQuality,
    bool CanModify,
    bool CanCopyText,
    bool CanAnnotate,
    bool CanFillForms,
    bool CanExtractForAccessibility,
    bool CanAssemble,
    int SecurityRevision,
    uint RawFlags)
{
    public bool IsEncrypted => SecurityRevision >= 0;

    public static DocumentPermissions Unrestricted => new(
        CanPrint: true,
        CanPrintHighQuality: true,
        CanModify: true,
        CanCopyText: true,
        CanAnnotate: true,
        CanFillForms: true,
        CanExtractForAccessibility: true,
        CanAssemble: true,
        SecurityRevision: -1,
        RawFlags: uint.MaxValue);

    public static DocumentPermissions FromRawFlags(uint flags, int securityRevision)
    {
        if (securityRevision < 0)
        {
            return Unrestricted;
        }

        // ISO 32000-1 Table 22 (1-based bits: bit 3=4, bit 4=8, bit 5=16, bit 6=32, bit 9=256, bit 10=512, bit 11=1024, bit 12=2048)
        bool print = (flags & (1u << 2)) != 0;
        bool modify = (flags & (1u << 3)) != 0;
        bool copy = (flags & (1u << 4)) != 0;
        bool annotate = (flags & (1u << 5)) != 0;
        bool fillForms = (flags & (1u << 8)) != 0;
        bool accessibility = (flags & (1u << 9)) != 0;
        bool assemble = (flags & (1u << 10)) != 0;
        bool printHq = (flags & (1u << 11)) != 0;

        return new DocumentPermissions(
            CanPrint: print,
            CanPrintHighQuality: print && printHq,
            CanModify: modify,
            CanCopyText: copy,
            CanAnnotate: annotate || modify,
            CanFillForms: fillForms || modify || annotate,
            CanExtractForAccessibility: accessibility || copy,
            CanAssemble: assemble || modify,
            SecurityRevision: securityRevision,
            RawFlags: flags);
    }
}
