namespace PdfReader.Core.Models;

public enum SignatureVerificationStatus
{
    Unknown = 0,
    Valid = 1,
    ValidUntrustedRoot = 2,
    InvalidTampered = 3
}

public sealed record DigitalSignatureInfo(
    int Index,
    SignatureVerificationStatus Status,
    string SignerName,
    string IssuerName,
    string SerialNumber,
    string Thumbprint,
    DateTimeOffset? ValidFrom,
    DateTimeOffset? ValidTo,
    string SigningTimeRaw,
    string Reason,
    string SubFilter,
    bool CoversWholeDocument,
    int DocMdpPermission,
    string StatusSummary);
