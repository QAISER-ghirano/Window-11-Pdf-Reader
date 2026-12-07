using System.Globalization;

namespace PdfReader.Core.Models;

public enum PdfAnnotationTool
{
    Cursor = 0,
    Highlight = 1,
    Draw = 2,
    Erase = 3,
    AddText = 4,
    AddNote = 5
}

public readonly record struct PdfAnnotationColor(byte A, byte R, byte G, byte B)
{
    public static PdfAnnotationColor Yellow => new(255, 255, 235, 59);
    public static PdfAnnotationColor Green => new(255, 118, 255, 122);
    public static PdfAnnotationColor Cyan => new(255, 79, 227, 255);
    public static PdfAnnotationColor Pink => new(255, 255, 138, 200);
    public static PdfAnnotationColor Red => new(255, 239, 83, 80);
    public static PdfAnnotationColor InkBlue => new(255, 0, 103, 192);
    public static PdfAnnotationColor InkBlack => new(255, 27, 27, 27);

    public string ToHex() => $"#{A:X2}{R:X2}{G:X2}{B:X2}";

    public static PdfAnnotationColor FromHex(string hex)
    {
        string clean = hex.TrimStart('#');
        if (clean.Length == 6 &&
            byte.TryParse(clean[..2], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out byte r) &&
            byte.TryParse(clean[2..4], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out byte g) &&
            byte.TryParse(clean[4..6], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out byte b))
        {
            return new PdfAnnotationColor(255, r, g, b);
        }

        if (clean.Length == 8 &&
            byte.TryParse(clean[..2], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out byte a) &&
            byte.TryParse(clean[2..4], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out r) &&
            byte.TryParse(clean[4..6], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out g) &&
            byte.TryParse(clean[6..8], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out b))
        {
            return new PdfAnnotationColor(a, r, g, b);
        }

        return Yellow;
    }
}

public abstract class PdfAnnotationModel
{
    public Guid Id { get; init; } = Guid.NewGuid();
    public int PageIndex { get; set; }
    public int NativeAnnotIndex { get; set; } = -1;
    public bool IsNew { get; set; } = true;
    public bool IsModified { get; set; }
    public bool IsDeleted { get; set; }
    public string Author { get; set; } = Environment.UserName;
    public DateTimeOffset ModifiedAt { get; set; } = DateTimeOffset.Now;

    public abstract PdfRect GetBoundingBox();
}

public sealed class HighlightAnnotationModel : PdfAnnotationModel
{
    public List<PdfRect> QuadRects { get; init; } = new();
    public PdfAnnotationColor Color { get; set; } = PdfAnnotationColor.Yellow;
    public double Opacity { get; set; } = 0.45;
    public string? LinkedComment { get; set; }

    public override PdfRect GetBoundingBox()
    {
        if (QuadRects.Count == 0)
        {
            return default;
        }

        double minX = QuadRects.Min(r => r.MinX);
        double maxX = QuadRects.Max(r => r.MaxX);
        double minY = QuadRects.Min(r => r.MinY);
        double maxY = QuadRects.Max(r => r.MaxY);
        return new PdfRect(minX, maxY, maxX, minY);
    }
}

public readonly record struct InkStrokePoint(double X, double Y, float Pressure = 0.5f);

public sealed class InkAnnotationModel : PdfAnnotationModel
{
    public List<List<InkStrokePoint>> Strokes { get; init; } = new();
    public PdfAnnotationColor Color { get; set; } = PdfAnnotationColor.InkBlue;
    public double StrokeWidth { get; set; } = 3.0;

    public override PdfRect GetBoundingBox()
    {
        var all = Strokes.SelectMany(s => s).ToList();
        if (all.Count == 0)
        {
            return default;
        }

        double pad = StrokeWidth;
        double minX = all.Min(p => p.X) - pad;
        double maxX = all.Max(p => p.X) + pad;
        double minY = all.Min(p => p.Y) - pad;
        double maxY = all.Max(p => p.Y) + pad;
        return new PdfRect(minX, maxY, maxX, minY);
    }
}

public sealed class FreeTextAnnotationModel : PdfAnnotationModel
{
    public PdfRect Bounds { get; set; }
    public string Text { get; set; } = string.Empty;
    public double FontSize { get; set; } = 14.0;
    public PdfAnnotationColor TextColor { get; set; } = PdfAnnotationColor.InkBlack;
    public double LineSpacing { get; set; } = 1.25;

    public override PdfRect GetBoundingBox() => Bounds.Normalized();
}

public sealed class StickyNoteAnnotationModel : PdfAnnotationModel
{
    public double X { get; set; }
    public double Y { get; set; }
    public string Text { get; set; } = string.Empty;
    public PdfAnnotationColor Color { get; set; } = PdfAnnotationColor.Yellow;
    public bool IsOpen { get; set; }

    public override PdfRect GetBoundingBox() => new(X - 12, Y + 12, X + 12, Y - 12);
}
