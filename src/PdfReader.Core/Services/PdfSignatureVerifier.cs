using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using System.Security.Cryptography.Pkcs;
using System.Security.Cryptography.X509Certificates;
using System.Text;

namespace PdfReader.Core.Services;

/// <summary>
/// Inspects digital signatures embedded in a PDF document using PDFium's signature APIs
/// and performs cryptographic CMS/PKCS#7 verification and X.509 certificate chain validation.
/// </summary>
public static unsafe class PdfSignatureVerifier
{
    public static Task<IReadOnlyList<DigitalSignatureInfo>> VerifyDocumentSignaturesAsync(
        PdfDocumentSession session,
        CancellationToken cancellationToken = default)
    {
        byte[] rawBytes = session.RawFileBytesSnapshot;
        return session.ExecuteAsync<IReadOnlyList<DigitalSignatureInfo>>((doc, _) =>
        {
            int count = PdfiumNative.FPDF_GetSignatureCount(doc);
            if (count <= 0)
            {
                return Array.Empty<DigitalSignatureInfo>();
            }

            var list = new List<DigitalSignatureInfo>(count);
            for (int i = 0; i < count; i++)
            {
                cancellationToken.ThrowIfCancellationRequested();
                IntPtr sig = PdfiumNative.FPDF_GetSignatureObject(doc, i);
                if (sig == IntPtr.Zero)
                {
                    continue;
                }

                string subFilter = ReadAscii(len =>
                {
                    byte[] buf = new byte[len];
                    fixed (byte* p = buf)
                    {
                        PdfiumNative.FPDFSignatureObj_GetSubFilter(sig, p, len);
                    }
                    return buf;
                }, () => PdfiumNative.FPDFSignatureObj_GetSubFilter(sig, null, 0));

                string reason = ReadUtf16(() => PdfiumNative.FPDFSignatureObj_GetReason(sig, null, 0),
                    (p, l) => PdfiumNative.FPDFSignatureObj_GetReason(sig, p, l));

                string signingTime = ReadAscii(len =>
                {
                    byte[] buf = new byte[len];
                    fixed (byte* p = buf)
                    {
                        PdfiumNative.FPDFSignatureObj_GetTime(sig, p, len);
                    }
                    return buf;
                }, () => PdfiumNative.FPDFSignatureObj_GetTime(sig, null, 0));

                int docMdp = (int)PdfiumNative.FPDFSignatureObj_GetDocMDPPermission(sig);

                uint rangeLen = PdfiumNative.FPDFSignatureObj_GetByteRange(sig, null, 0);
                int[] byteRange = Array.Empty<int>();
                if (rangeLen > 0)
                {
                    byteRange = new int[rangeLen];
                    fixed (int* rp = byteRange)
                    {
                        PdfiumNative.FPDFSignatureObj_GetByteRange(sig, rp, rangeLen);
                    }
                }

                uint contentsLen = PdfiumNative.FPDFSignatureObj_GetContents(sig, null, 0);
                byte[] pkcsContents = Array.Empty<byte>();
                if (contentsLen > 0)
                {
                    pkcsContents = new byte[contentsLen];
                    fixed (byte* cp = pkcsContents)
                    {
                        PdfiumNative.FPDFSignatureObj_GetContents(sig, cp, contentsLen);
                    }
                }

                list.Add(VerifySignaturePayload(
                    i,
                    rawBytes,
                    byteRange,
                    pkcsContents,
                    subFilter,
                    reason,
                    signingTime,
                    docMdp));
            }

            return list;
        }, PdfWorkPriority.Normal, cancellationToken);
    }

    public static DigitalSignatureInfo VerifySignaturePayload(
        int index,
        byte[] documentBytes,
        int[] byteRange,
        byte[] pkcsContents,
        string subFilter,
        string reason,
        string signingTimeRaw,
        int docMdpPermission)
    {
        bool coversWholeDoc = byteRange.Length >= 4 &&
                              byteRange[0] == 0 &&
                              byteRange[2] + byteRange[3] == documentBytes.Length;

        if (pkcsContents.Length == 0 || byteRange.Length < 4 || byteRange.Length % 2 != 0)
        {
            return new DigitalSignatureInfo(
                index,
                SignatureVerificationStatus.Unknown,
                "Unknown Signer",
                string.Empty,
                string.Empty,
                string.Empty,
                null,
                null,
                signingTimeRaw,
                reason,
                subFilter,
                coversWholeDoc,
                docMdpPermission,
                "Signature payload or byte range is incomplete.");
        }

        try
        {
            byte[] signedData = ExtractSignedByteRanges(documentBytes, byteRange);
            var contentInfo = new ContentInfo(signedData);
            var signedCms = new SignedCms(contentInfo, detached: true);
            signedCms.Decode(pkcsContents);

            X509Certificate2? cert = signedCms.SignerInfos.Count > 0
                ? signedCms.SignerInfos[0].Certificate ?? signedCms.Certificates.Cast<X509Certificate2>().FirstOrDefault()
                : signedCms.Certificates.Cast<X509Certificate2>().FirstOrDefault();

            string signerName = cert?.GetNameInfo(X509NameType.SimpleName, forIssuer: false) ?? "Unknown Signer";
            string issuerName = cert?.GetNameInfo(X509NameType.SimpleName, forIssuer: true) ?? string.Empty;
            string serial = cert?.SerialNumber ?? string.Empty;
            string thumbprint = cert?.Thumbprint ?? string.Empty;
            DateTimeOffset? validFrom = cert is not null ? new DateTimeOffset(cert.NotBefore) : null;
            DateTimeOffset? validTo = cert is not null ? new DateTimeOffset(cert.NotAfter) : null;

            bool integrityOk = false;
            try
            {
                signedCms.CheckSignature(verifySignatureOnly: true);
                integrityOk = true;
            }
            catch
            {
                integrityOk = false;
            }

            if (!integrityOk)
            {
                return new DigitalSignatureInfo(
                    index,
                    SignatureVerificationStatus.InvalidTampered,
                    signerName,
                    issuerName,
                    serial,
                    thumbprint,
                    validFrom,
                    validTo,
                    signingTimeRaw,
                    reason,
                    subFilter,
                    coversWholeDoc,
                    docMdpPermission,
                    "Signature is INVALID: document bytes do not match the cryptographic digest.");
            }

            bool chainTrusted = false;
            if (cert is not null)
            {
                using var chain = new X509Chain();
                chain.ChainPolicy.RevocationMode = X509RevocationMode.NoCheck;
                chain.ChainPolicy.ExtraStore.AddRange(signedCms.Certificates);
                chainTrusted = chain.Build(cert);
            }

            SignatureVerificationStatus status = chainTrusted
                ? SignatureVerificationStatus.Valid
                : SignatureVerificationStatus.ValidUntrustedRoot;

            string summary = chainTrusted
                ? (coversWholeDoc
                    ? "Signature is VALID and signed by a trusted certificate."
                    : "Signature is VALID for the signed revision (subsequent incremental updates exist).")
                : "Document integrity verified, but the signer certificate root is not in Windows Trusted Roots.";

            return new DigitalSignatureInfo(
                index,
                status,
                signerName,
                issuerName,
                serial,
                thumbprint,
                validFrom,
                validTo,
                signingTimeRaw,
                reason,
                subFilter,
                coversWholeDoc,
                docMdpPermission,
                summary);
        }
        catch (Exception ex)
        {
            return new DigitalSignatureInfo(
                index,
                SignatureVerificationStatus.Unknown,
                "Unparsed Signature",
                string.Empty,
                string.Empty,
                string.Empty,
                null,
                null,
                signingTimeRaw,
                reason,
                subFilter,
                coversWholeDoc,
                docMdpPermission,
                $"Unable to verify signature ({ex.Message}).");
        }
    }

    public static byte[] ExtractSignedByteRanges(byte[] documentBytes, int[] byteRange)
    {
        int totalLength = 0;
        for (int i = 0; i + 1 < byteRange.Length; i += 2)
        {
            int offset = byteRange[i];
            int len = byteRange[i + 1];
            if (offset < 0 || len < 0 || offset + len > documentBytes.Length)
            {
                throw new ArgumentOutOfRangeException(nameof(byteRange), "ByteRange exceeds document length.");
            }
            totalLength += len;
        }

        byte[] output = new byte[totalLength];
        int cursor = 0;
        for (int i = 0; i + 1 < byteRange.Length; i += 2)
        {
            int offset = byteRange[i];
            int len = byteRange[i + 1];
            Buffer.BlockCopy(documentBytes, offset, output, cursor, len);
            cursor += len;
        }
        return output;
    }

    private static string ReadAscii(Func<uint, byte[]> reader, Func<uint> lengthQuery)
    {
        uint len = lengthQuery();
        if (len <= 1)
        {
            return string.Empty;
        }

        byte[] buf = reader(len);
        return Encoding.ASCII.GetString(buf, 0, (int)len - 1).TrimEnd('\0');
    }

    private delegate uint Utf16SignatureReader(void* buffer, uint length);

    private static string ReadUtf16(Func<uint> lengthQuery, Utf16SignatureReader reader)
    {
        uint len = lengthQuery();
        if (len <= 2)
        {
            return string.Empty;
        }

        byte[] buf = new byte[len];
        fixed (byte* p = buf)
        {
            reader(p, len);
        }
        return Encoding.Unicode.GetString(buf, 0, (int)len).TrimEnd('\0');
    }
}
