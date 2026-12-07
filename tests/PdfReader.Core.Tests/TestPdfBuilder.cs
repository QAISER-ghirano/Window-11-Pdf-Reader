using PdfSharpCore.Drawing;
using PdfSharpCore.Pdf;
using PdfSharpCore.Pdf.AcroForms;
using PdfSharpCore.Pdf.Advanced;
using PdfSharpCore.Pdf.Security;

namespace PdfReader.Core.Tests;

public static class TestPdfBuilder
{
    public static string CreateSampleMultiPagePdf(string path)
    {
        using var doc = new PdfDocument();
        doc.Info.Title = "PDF Reader Integration Sample";

        var font = new XFont("Arial", 16, XFontStyle.Regular);
        var boldFont = new XFont("Arial", 20, XFontStyle.Bold);

        PdfPage p1 = doc.AddPage();
        using (XGraphics gfx = XGraphics.FromPdfPage(p1))
        {
            gfx.DrawString("Chapter 1: PDF Reader Architecture", boldFont, XBrushes.Black, new XPoint(60, 80));
            gfx.DrawString("Fluency in WinUI 3 and PDFium rendering.", font, XBrushes.DarkBlue, new XPoint(60, 120));
            gfx.DrawString("Searchable keyword: FluentDesign2026.", font, XBrushes.Black, new XPoint(60, 160));
        }

        PdfPage p2 = doc.AddPage();
        using (XGraphics gfx = XGraphics.FromPdfPage(p2))
        {
            gfx.DrawString("Chapter 2: Annotations and Forms", boldFont, XBrushes.Black, new XPoint(60, 80));
            gfx.DrawString("Second occurrence of FluentDesign2026 appears here.", font, XBrushes.Black, new XPoint(60, 120));
        }

        PdfOutline root = doc.Outlines.Add("Chapter 1: Architecture", p1, true);
        root.Outlines.Add("Section 1.1: Overview", p1, true);
        doc.Outlines.Add("Chapter 2: Annotations", p2, true);

        doc.Save(path);
        return path;
    }

    public static string CreateProtectedPdf(string path, string userPassword, string ownerPassword)
    {
        using var doc = new PdfDocument();
        PdfPage page = doc.AddPage();
        using (XGraphics gfx = XGraphics.FromPdfPage(page))
        {
            gfx.DrawString("Confidential Document Content", new XFont("Arial", 18, XFontStyle.Bold), XBrushes.Black, new XPoint(72, 100));
        }

        PdfSecuritySettings sec = doc.SecuritySettings;
        sec.UserPassword = userPassword;
        sec.OwnerPassword = ownerPassword;
        sec.PermitPrint = false;
        sec.PermitFullQualityPrint = false;
        sec.PermitModifyDocument = false;
        sec.PermitExtractContent = false;
        sec.PermitAccessibilityExtractContent = false;
        sec.PermitAssembleDocument = false;
        sec.PermitAnnotations = false;
        sec.PermitFormsFill = true;

        doc.Save(path);
        return path;
    }

    public static string CreateAcroFormPdf(string path)
    {
        using var doc = new PdfDocument();
        PdfPage page = doc.AddPage();
        using (XGraphics gfx = XGraphics.FromPdfPage(page))
        {
            gfx.DrawString("Interactive AcroForm Test", new XFont("Arial", 16, XFontStyle.Bold), XBrushes.Black, new XPoint(50, 60));
        }

        // Build standard AcroForm dictionary with a TextBox (/Tx) and CheckBox (/Btn)
        var catalog = doc.Internals.Catalog;
        var acroForm = new PdfDictionary(doc);
        var fields = new PdfArray(doc);

        var textField = new PdfDictionary(doc);
        textField.Elements.SetName("/FT", "/Tx");
        textField.Elements.SetName("/Subtype", "/Widget");
        textField.Elements.SetName("/Type", "/Annot");
        textField.Elements.SetString("/T", "FullName");
        textField.Elements.SetString("/V", "Initial Name");
        textField.Elements.SetString("/DA", "/Helv 12 Tf 0 g");
        textField.Elements.Add("/Rect", new PdfArray(doc, new PdfInteger(50), new PdfInteger(680), new PdfInteger(300), new PdfInteger(710)));
        textField.Elements.Add("/P", page.Reference!);
        doc.Internals.AddObject(textField);

        var checkBox = new PdfDictionary(doc);
        checkBox.Elements.SetName("/FT", "/Btn");
        checkBox.Elements.SetName("/Subtype", "/Widget");
        checkBox.Elements.SetName("/Type", "/Annot");
        checkBox.Elements.SetString("/T", "AgreeTerms");
        checkBox.Elements.SetName("/V", "/Off");
        checkBox.Elements.SetName("/AS", "/Off");
        checkBox.Elements.Add("/Rect", new PdfArray(doc, new PdfInteger(50), new PdfInteger(630), new PdfInteger(70), new PdfInteger(650)));
        checkBox.Elements.Add("/P", page.Reference!);
        doc.Internals.AddObject(checkBox);

        fields.Elements.Add(textField.Reference!);
        fields.Elements.Add(checkBox.Reference!);
        acroForm.Elements.Add("/Fields", fields);
        acroForm.Elements.SetBoolean("/NeedAppearances", true);
        catalog.Elements.Add("/AcroForm", acroForm);

        var annots = new PdfArray(doc);
        annots.Elements.Add(textField.Reference!);
        annots.Elements.Add(checkBox.Reference!);
        page.Elements.Add("/Annots", annots);

        doc.Save(path);
        return path;
    }
}
