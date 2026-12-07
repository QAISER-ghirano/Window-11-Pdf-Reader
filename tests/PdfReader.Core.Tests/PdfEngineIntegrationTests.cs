using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using PdfReader.Core.Services;
using System.Security.Cryptography;
using System.Security.Cryptography.Pkcs;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using Xunit;

namespace PdfReader.Core.Tests;

public sealed class PdfEngineIntegrationTests : IDisposable
{
    private readonly string _tempDir;

    public PdfEngineIntegrationTests()
    {
        _tempDir = Path.Combine(Path.GetTempPath(), $"PdfReaderTests_{Guid.NewGuid():N}");
        Directory.CreateDirectory(_tempDir);
    }

    public void Dispose()
    {
        if (Directory.Exists(_tempDir))
        {
            try { Directory.Delete(_tempDir, recursive: true); } catch { }
        }
    }

    [Fact]
    public async Task OpenRenderAndDarkModeInversion_ProducesVisiblePixels()
    {
        string pdfPath = TestPdfBuilder.CreateSampleMultiPagePdf(Path.Combine(_tempDir, "sample.pdf"));
        byte[] bytes = await File.ReadAllBytesAsync(pdfPath);

        using PdfDocumentSession session = await PdfDocumentSession.OpenAsync(bytes, pdfPath);
        Assert.Equal(2, session.PageCount);
        Assert.Equal(2, session.Bookmarks.Count);
        Assert.Single(session.Bookmarks[0].Children);

        RenderedPageBuffer light = await session.RenderPageAsync(0, 1.5, 0, darkModeInversion: false);
        Assert.True(light.PixelWidth > 0 && light.PixelHeight > 0);

        // Verify white background exists AND dark text pixels exist
        bool hasWhite = false, hasDark = false;
        for (int i = 0; i < light.BgraPixels.Length; i += 4)
        {
            byte b = light.BgraPixels[i];
            byte g = light.BgraPixels[i + 1];
            byte r = light.BgraPixels[i + 2];
            if (r > 245 && g > 245 && b > 245) hasWhite = true;
            if (r < 40 && g < 40 && b < 40) hasDark = true;
            if (hasWhite && hasDark) break;
        }
        Assert.True(hasWhite && hasDark);

        RenderedPageBuffer dark = await session.RenderPageAsync(0, 1.5, 0, darkModeInversion: true);
        // White paper background should invert to dark (~24-35)
        Assert.True(dark.BgraPixels[0] < 50 && dark.BgraPixels[1] < 50 && dark.BgraPixels[2] < 50);
    }

    [Fact]
    public async Task FullTextSearch_FindsCaseSensitiveAndInsensitiveMatches()
    {
        string pdfPath = TestPdfBuilder.CreateSampleMultiPagePdf(Path.Combine(_tempDir, "search.pdf"));
        byte[] bytes = await File.ReadAllBytesAsync(pdfPath);
        using PdfDocumentSession session = await PdfDocumentSession.OpenAsync(bytes, pdfPath);

        IReadOnlyList<SearchMatch> exact = await PdfSearchEngine.SearchAsync(session, "FluentDesign2026", matchCase: true);
        Assert.Equal(2, exact.Count);
        Assert.Equal(0, exact[0].PageIndex);
        Assert.Equal(1, exact[1].PageIndex);
        Assert.NotEmpty(exact[0].Rects);

        IReadOnlyList<SearchMatch> wrongCase = await PdfSearchEngine.SearchAsync(session, "fluentdesign2026", matchCase: true);
        Assert.Empty(wrongCase);

        IReadOnlyList<SearchMatch> insensitive = await PdfSearchEngine.SearchAsync(session, "fluentdesign2026", matchCase: false);
        Assert.Equal(2, insensitive.Count);
    }

    [Fact]
    public async Task TextLayoutCaretMovementAndParagraphs_WorkAcrossPage()
    {
        string pdfPath = TestPdfBuilder.CreateSampleMultiPagePdf(Path.Combine(_tempDir, "layout.pdf"));
        byte[] bytes = await File.ReadAllBytesAsync(pdfPath);
        using PdfDocumentSession session = await PdfDocumentSession.OpenAsync(bytes, pdfPath);

        PageTextLayout layout = await PdfTextLayoutService.GetPageTextLayoutAsync(session, 0);
        Assert.Contains("Architecture", layout.FullText);
        Assert.True(layout.Characters.Count > 20);

        var startCaret = new CaretPosition(0, 0, layout.Characters[0].Bounds);
        CaretPosition right = PdfTextLayoutService.MoveCaret(layout, startCaret, CaretMoveDirection.WordRight);
        Assert.True(right.CharIndex > 0);

        CaretPosition down = PdfTextLayoutService.MoveCaret(layout, startCaret, CaretMoveDirection.Down);
        Assert.True(down.CharIndex > 0);

        IReadOnlyList<ReadingParagraph> paragraphs = await PdfTextLayoutService.BuildReadingParagraphsAsync(session);
        Assert.True(paragraphs.Count >= 2);
        Assert.NotEmpty(paragraphs[0].Words);
    }

    [Fact]
    public async Task AnnotationAndRotationPersistence_RoundTripsThroughSaveAsCopy()
    {
        string pdfPath = TestPdfBuilder.CreateSampleMultiPagePdf(Path.Combine(_tempDir, "annot.pdf"));
        string savedPath = Path.Combine(_tempDir, "annot_saved.pdf");
        byte[] bytes = await File.ReadAllBytesAsync(pdfPath);

        using (PdfDocumentSession session = await PdfDocumentSession.OpenAsync(bytes, pdfPath))
        {
            var pageAnnots = new Dictionary<int, List<PdfAnnotationModel>>
            {
                [0] = new List<PdfAnnotationModel>
                {
                    new HighlightAnnotationModel
                    {
                        PageIndex = 0,
                        QuadRects = { new PdfRect(60, 700, 220, 680) },
                        Color = PdfAnnotationColor.Yellow,
                        Opacity = 0.5,
                        LinkedComment = "Key architecture point"
                    },
                    new InkAnnotationModel
                    {
                        PageIndex = 0,
                        Color = PdfAnnotationColor.InkBlue,
                        StrokeWidth = 4.0,
                        Strokes =
                        {
                            new List<InkStrokePoint>
                            {
                                new(100, 500),
                                new(150, 520),
                                new(200, 495)
                            }
                        }
                    },
                    new FreeTextAnnotationModel
                    {
                        PageIndex = 0,
                        Bounds = new PdfRect(100, 420, 280, 360),
                        Text = "Reviewed and approved",
                        FontSize = 14,
                        TextColor = PdfAnnotationColor.Red
                    },
                    new StickyNoteAnnotationModel
                    {
                        PageIndex = 0,
                        X = 350,
                        Y = 600,
                        Text = "Verify section 2",
                        Color = PdfAnnotationColor.Cyan
                    }
                }
            };

            await PdfAnnotationSerializer.SaveDocumentAsync(
                session,
                savedPath,
                pageAnnots,
                new Dictionary<int, List<PdfFormFieldModel>>(),
                userRotationDeltaDegrees: 90);
        }

        byte[] reloadedBytes = await File.ReadAllBytesAsync(savedPath);
        using PdfDocumentSession reloaded = await PdfDocumentSession.OpenAsync(reloadedBytes, savedPath);
        Assert.Equal(90, reloaded.Pages[0].BaseRotationDegrees);

        List<PdfAnnotationModel> loadedAnnots = await reloaded.GetAnnotationsAsync(0);
        Assert.Contains(loadedAnnots, a => a is HighlightAnnotationModel h && h.LinkedComment == "Key architecture point");
        Assert.Contains(loadedAnnots, a => a is InkAnnotationModel ink && ink.Strokes.Count == 1 && ink.Strokes[0].Count == 3);
        Assert.Contains(loadedAnnots, a => a is FreeTextAnnotationModel ft && ft.Text == "Reviewed and approved");
        Assert.Contains(loadedAnnots, a => a is StickyNoteAnnotationModel sn && sn.Text == "Verify section 2");
    }

    [Fact]
    public async Task AcroFormFields_LoadAndPersistUpdatedValues()
    {
        string pdfPath = TestPdfBuilder.CreateAcroFormPdf(Path.Combine(_tempDir, "form.pdf"));
        string savedPath = Path.Combine(_tempDir, "form_saved.pdf");
        byte[] bytes = await File.ReadAllBytesAsync(pdfPath);

        using (PdfDocumentSession session = await PdfDocumentSession.OpenAsync(bytes, pdfPath))
        {
            List<PdfFormFieldModel> fields = await session.GetFormFieldsAsync(0);
            Assert.Equal(2, fields.Count);

            PdfFormFieldModel textField = fields.Single(f => f.FieldType == PdfFormFieldType.TextField);
            PdfFormFieldModel checkBox = fields.Single(f => f.FieldType == PdfFormFieldType.CheckBox);

            textField.Value = "Ada Lovelace";
            textField.IsDirty = true;

            checkBox.IsChecked = true;
            checkBox.Value = checkBox.ExportValue;
            checkBox.IsDirty = true;

            await PdfAnnotationSerializer.SaveDocumentAsync(
                session,
                savedPath,
                new Dictionary<int, List<PdfAnnotationModel>>(),
                new Dictionary<int, List<PdfFormFieldModel>> { [0] = fields },
                userRotationDeltaDegrees: 0);
        }

        byte[] reloadedBytes = await File.ReadAllBytesAsync(savedPath);
        using PdfDocumentSession reloaded = await PdfDocumentSession.OpenAsync(reloadedBytes, savedPath);
        List<PdfFormFieldModel> reloadedFields = await reloaded.GetFormFieldsAsync(0);

        Assert.Equal("Ada Lovelace", reloadedFields.Single(f => f.FieldType == PdfFormFieldType.TextField).Value);
        Assert.True(reloadedFields.Single(f => f.FieldType == PdfFormFieldType.CheckBox).IsChecked);
    }

    [Fact]
    public async Task PasswordProtectedPdf_RequiresPasswordAndRespectsPermissions()
    {
        string pdfPath = TestPdfBuilder.CreateProtectedPdf(Path.Combine(_tempDir, "locked.pdf"), "secret123", "owner456");
        byte[] bytes = await File.ReadAllBytesAsync(pdfPath);

        await Assert.ThrowsAsync<PdfPasswordRequiredException>(() =>
            PdfDocumentSession.OpenAsync(bytes, pdfPath, password: null));

        await Assert.ThrowsAsync<PdfPasswordRequiredException>(() =>
            PdfDocumentSession.OpenAsync(bytes, pdfPath, password: "wrong"));

        using PdfDocumentSession unlocked = await PdfDocumentSession.OpenAsync(bytes, pdfPath, password: "secret123");
        Assert.True(unlocked.Permissions.IsEncrypted);
        Assert.False(unlocked.Permissions.CanPrint);
        Assert.False(unlocked.Permissions.CanCopyText);
        Assert.False(unlocked.Permissions.CanAnnotate);
        Assert.True(unlocked.Permissions.CanFillForms);
    }

    [Fact]
    public void UndoRedoManager_ExecutesAndReversesActions()
    {
        var manager = new UndoRedoManager();
        int value = 0;

        manager.RecordAndExecute(new DelegateUndoAction("Set 42", () => value = 42, () => value = 0));
        Assert.Equal(42, value);
        Assert.True(manager.CanUndo);
        Assert.False(manager.CanRedo);

        Assert.True(manager.Undo());
        Assert.Equal(0, value);
        Assert.False(manager.CanUndo);
        Assert.True(manager.CanRedo);

        Assert.True(manager.Redo());
        Assert.Equal(42, value);
    }

    [Fact]
    public void SignatureVerifier_VerifiesCmsDetachedSignatureAndDetectsTampering()
    {
        byte[] part1 = Encoding.UTF8.GetBytes("%PDF-1.7\n1 0 obj << /Type /Catalog >> endobj\n");
        byte[] placeholder = new byte[128];
        byte[] part2 = Encoding.UTF8.GetBytes("\ntrailer << /Root 1 0 R >>\n%%EOF");

        byte[] fullDoc = part1.Concat(placeholder).Concat(part2).ToArray();
        int[] byteRange = { 0, part1.Length, part1.Length + placeholder.Length, part2.Length };
        byte[] signedContent = PdfSignatureVerifier.ExtractSignedByteRanges(fullDoc, byteRange);

        using var rsa = RSA.Create(2048);
        var req = new CertificateRequest("CN=PDF Reader Test Signer", rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
        using X509Certificate2 cert = req.CreateSelfSigned(DateTimeOffset.UtcNow.AddDays(-1), DateTimeOffset.UtcNow.AddYears(1));

        var cms = new SignedCms(new ContentInfo(signedContent), detached: true);
        cms.ComputeSignature(new CmsSigner(SubjectIdentifierType.IssuerAndSerialNumber, cert));
        byte[] pkcsBytes = cms.Encode();

        DigitalSignatureInfo info = PdfSignatureVerifier.VerifySignaturePayload(
            0,
            fullDoc,
            byteRange,
            pkcsBytes,
            "adbe.pkcs7.detached",
            "Approval",
            "D:20261207090000Z",
            docMdpPermission: 2);

        Assert.Equal("PDF Reader Test Signer", info.SignerName);
        Assert.True(info.CoversWholeDocument);
        Assert.NotEqual(SignatureVerificationStatus.InvalidTampered, info.Status);

        // Tamper one byte inside signed range and confirm cryptographic failure detection
        byte[] tampered = (byte[])fullDoc.Clone();
        tampered[5] ^= 0xFF;
        DigitalSignatureInfo tamperedInfo = PdfSignatureVerifier.VerifySignaturePayload(
            0,
            tampered,
            byteRange,
            pkcsBytes,
            "adbe.pkcs7.detached",
            "Approval",
            "D:20261207090000Z",
            docMdpPermission: 2);

        Assert.Equal(SignatureVerificationStatus.InvalidTampered, tamperedInfo.Status);
    }

    [Fact]
    public async Task HighlightAndFreeText_RenderVisiblePixelsAfterSaveAndReload()
    {
        string pdfPath = TestPdfBuilder.CreateSampleMultiPagePdf(Path.Combine(_tempDir, "vis_annot.pdf"));
        string savedPath = Path.Combine(_tempDir, "vis_annot_saved.pdf");
        byte[] bytes = await File.ReadAllBytesAsync(pdfPath);

        // Place annotations on clean white regions in lower half of page 0
        var hlRect = new PdfRect(70, 260, 260, 235);
        var ftRect = new PdfRect(70, 210, 320, 140);

        using (PdfDocumentSession session = await PdfDocumentSession.OpenAsync(bytes, pdfPath))
        {
            var pageAnnots = new Dictionary<int, List<PdfAnnotationModel>>
            {
                [0] = new List<PdfAnnotationModel>
                {
                    new HighlightAnnotationModel
                    {
                        PageIndex = 0,
                        QuadRects = { hlRect },
                        Color = PdfAnnotationColor.Yellow,
                        Opacity = 0.5
                    },
                    new FreeTextAnnotationModel
                    {
                        PageIndex = 0,
                        Bounds = ftRect,
                        Text = "Hello PDF Reader",
                        FontSize = 18,
                        TextColor = PdfAnnotationColor.Red
                    }
                }
            };

            await PdfAnnotationSerializer.SaveDocumentAsync(
                session,
                savedPath,
                pageAnnots,
                new Dictionary<int, List<PdfFormFieldModel>>(),
                userRotationDeltaDegrees: 0);
        }

        byte[] reloadedBytes = await File.ReadAllBytesAsync(savedPath);
        using PdfDocumentSession reloaded = await PdfDocumentSession.OpenAsync(reloadedBytes, savedPath);

        List<PdfAnnotationModel> loadedAnnots = await reloaded.GetAnnotationsAsync(0);
        Assert.Contains(loadedAnnots, a => a is HighlightAnnotationModel);
        Assert.Contains(loadedAnnots, a => a is FreeTextAnnotationModel ft && ft.Text == "Hello PDF Reader");

        const double scale = 1.5;
        RenderedPageBuffer rendered = await reloaded.RenderPageAsync(0, scale, 0, darkModeInversion: false, includeAnnotations: true);
        PdfPageInfo pageInfo = reloaded.Pages[0];

        static bool HasNonWhitePixelsInRect(RenderedPageBuffer buf, PdfPageInfo info, PdfRect pdfRect, double s, Func<byte, byte, byte, bool> predicate)
        {
            PdfRect px = info.PdfRectToDipRect(pdfRect, 0, s);
            int minX = Math.Clamp((int)Math.Floor(px.MinX), 0, buf.PixelWidth - 1);
            int maxX = Math.Clamp((int)Math.Ceiling(px.MaxX), 0, buf.PixelWidth - 1);
            int minY = Math.Clamp((int)Math.Floor(px.MinY), 0, buf.PixelHeight - 1);
            int maxY = Math.Clamp((int)Math.Ceiling(px.MaxY), 0, buf.PixelHeight - 1);

            for (int y = minY; y <= maxY; y++)
            {
                for (int x = minX; x <= maxX; x++)
                {
                    int idx = (y * buf.PixelWidth + x) * 4;
                    byte b = buf.BgraPixels[idx];
                    byte g = buf.BgraPixels[idx + 1];
                    byte r = buf.BgraPixels[idx + 2];
                    if (predicate(r, g, b))
                    {
                        return true;
                    }
                }
            }
            return false;
        }

        bool hasYellowHighlightPixels = HasNonWhitePixelsInRect(rendered, pageInfo, hlRect, scale, (r, g, b) => r > 220 && g > 210 && b < 220);
        bool hasRedFreeTextPixels = HasNonWhitePixelsInRect(rendered, pageInfo, ftRect, scale, (r, g, b) => r > 150 && g < 150 && b < 150);

        Assert.True(hasYellowHighlightPixels, "Expected visible yellow pixels inside Highlight bounds after save and reload.");
        Assert.True(hasRedFreeTextPixels, "Expected visible red pixels inside FreeText bounds after save and reload.");
    }
}
