using System.Globalization;

namespace PdfReader.Core.Models;

public enum PdfAnnotationTool
{
    Cursor = 0,
    Highlight = 1,
    Draw = 2,
    Erase = 3,
    AddText = 4,
    AddNote = 5,
    ShapeRectangle = 6,
    ShapeEllipse = 7,
    ShapeArrow = 8
}

public enum PdfShapeKind
{
    Rectangle = 0,
    Ellipse = 1,
    Arrow = 2
}

public sealed class PenPreset
{
    public string Name { get; set; } = "Pen";
    public PdfAnnotationColor Color { get; set; } = PdfAnnotationColor.InkBlue;
    public double StrokeWidth { get; set; } = 3.0;
    public double Opacity { get; set; } = 1.0;
}

public sealed class HighlighterPreset
{
    public string Name { get; set; } = "Highlighter";
    public PdfAnnotationColor Color { get; set; } = PdfAnnotationColor.Yellow;
    public double Opacity { get; set; } = 0.45;
    public bool IsFreehand { get; set; }
    public double FreehandWidth { get; set; } = 16.0;
}

public readonly record struct PdfAnnotationColor(byte A, byte R, byte G, byte B)
{
    public static PdfAnnotationColor Yellow => new(255, 255, 235, 59);
    public static PdfAnnotationColor Green => new(255, 118, 255, 122);
    public static PdfAnnotationColor Cyan => new(255, 79, 227, 255);
    public static PdfAnnotationColor Pink => new(255, 255, 138, 200);
    public static PdfAnnotationColor Red => new(255, 239, 83, 80);
    public static PdfAnnotationColor Orange => new(255, 255, 152, 0);
    public static PdfAnnotationColor Purple => new(255, 156, 39, 176);
    public static PdfAnnotationColor Teal => new(255, 0, 150, 136);
    public static PdfAnnotationColor Lavender => new(255, 197, 163, 255);
    public static PdfAnnotationColor Lime => new(255, 205, 220, 57);
    public static PdfAnnotationColor InkBlue => new(255, 0, 103, 192);
    public static PdfAnnotationColor InkBlack => new(255, 27, 27, 27);
    public static PdfAnnotationColor InkRed => new(255, 209, 52, 56);
    public static PdfAnnotationColor InkGreen => new(255, 16, 124, 16);
    public static PdfAnnotationColor White => new(255, 255, 255, 255);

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

public sealed class ShapeAnnotationModel : PdfAnnotationModel
{
    public PdfShapeKind Kind { get; set; } = PdfShapeKind.Rectangle;
    public PdfPoint StartPoint { get; set; }
    public PdfPoint EndPoint { get; set; }
    public PdfAnnotationColor StrokeColor { get; set; } = PdfAnnotationColor.InkRed;
    public PdfAnnotationColor? FillColor { get; set; }
    public double StrokeWidth { get; set; } = 2.5;
    public double Opacity { get; set; } = 1.0;

    public PdfRect ShapeBounds => new(
        Math.Min(StartPoint.X, EndPoint.X),
        Math.Max(StartPoint.Y, EndPoint.Y),
        Math.Max(StartPoint.X, EndPoint.X),
        Math.Min(StartPoint.Y, EndPoint.Y));

    public static (PdfPoint WingLeft, PdfPoint WingRight) BuildArrowHeadPoints(
        PdfPoint start,
        PdfPoint end,
        double strokeWidth)
    {
        double dx = end.X - start.X;
        double dy = end.Y - start.Y;
        double len = double.Hypot(dx, dy);
        if (len < 1e-4)
        {
            return (end, end);
        }

        double ux = dx / len;
        double uy = dy / len;
        double maxHead = Math.Min(28.0, len * 0.45);
        double minHead = Math.Min(9.0, maxHead);
        double headLen = Math.Clamp(Math.Max(strokeWidth * 4.2, len * 0.16), minHead, maxHead);
        double angle = Math.PI / 6.0; // 30 degrees each side
        double cos = Math.Cos(angle);
        double sin = Math.Sin(angle);

        double wx1 = end.X - headLen * (ux * cos - uy * sin);
        double wy1 = end.Y - headLen * (ux * sin + uy * cos);
        double wx2 = end.X - headLen * (ux * cos + uy * sin);
        double wy2 = end.Y - headLen * (-ux * sin + uy * cos);
        return (new PdfPoint(wx1, wy1), new PdfPoint(wx2, wy2));
    }

    public override PdfRect GetBoundingBox()
    {
        double pad = Math.Max(4.0, StrokeWidth + (Kind == PdfShapeKind.Arrow ? 14.0 : 2.0));
        PdfRect b = ShapeBounds;
        return new PdfRect(b.MinX - pad, b.MaxY + pad, b.MaxX + pad, b.MinY - pad);
    }
}

public sealed class ImageAnnotationModel : PdfAnnotationModel
{
    public PdfRect Bounds { get; set; }

    /// <summary>
    /// Premultiplied BGRA8 pixel buffer (width * height * 4 bytes), ready for direct rendering
    /// and PDFium stamp serialization.
    /// </summary>
    public byte[] BgraPixels { get; set; } = Array.Empty<byte>();
    public int PixelWidth { get; set; }
    public int PixelHeight { get; set; }
    public double Opacity { get; set; } = 1.0;

    public override PdfRect GetBoundingBox() => Bounds.Normalized();
}

/// <summary>
/// Represents other saved PDF annotation subtypes (Underline, Strikeout, Squiggly, Line,
/// Polygon, Polyline, non-image Stamp, etc.) so users can erase them cleanly too.
/// </summary>
public sealed class GenericAnnotationModel : PdfAnnotationModel
{
    public PdfRect Bounds { get; set; }
    public string SubtypeName { get; set; } = "Annotation";

    public override PdfRect GetBoundingBox() => Bounds.Normalized();
}
