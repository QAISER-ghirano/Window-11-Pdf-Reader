namespace PdfReader.Core.Models;

public sealed record PdfPageInfo(
    int PageIndex,
    double WidthPoints,
    double HeightPoints,
    int BaseRotationDegrees,
    double OriginX = 0,
    double OriginY = 0,
    double AxisXx = 1,
    double AxisXy = 0,
    double AxisYx = 0,
    double AxisYy = -1)
{
    public int EffectiveRotationDegrees(int userRotationDeltaDegrees)
    {
        int total = (BaseRotationDegrees + userRotationDeltaDegrees) % 360;
        return total < 0 ? total + 360 : total;
    }

    public static int NormalizeDelta(int deltaDegrees)
    {
        int total = deltaDegrees % 360;
        return total < 0 ? total + 360 : total;
    }

    public PdfSize GetRotatedSize(int userRotationDeltaDegrees)
    {
        int rot = NormalizeDelta(userRotationDeltaDegrees);
        return rot is 90 or 270
            ? new PdfSize(HeightPoints, WidthPoints)
            : new PdfSize(WidthPoints, HeightPoints);
    }

    public PdfPoint PdfToDip(double pdfX, double pdfY, int userRotationDeltaDegrees, double dipScale)
    {
        double bx = OriginX + AxisXx * pdfX + AxisYx * pdfY;
        double by = OriginY + AxisXy * pdfX + AxisYy * pdfY;

        int rot = NormalizeDelta(userRotationDeltaDegrees);
        return rot switch
        {
            90 => new PdfPoint((HeightPoints - by) * dipScale, bx * dipScale),
            180 => new PdfPoint((WidthPoints - bx) * dipScale, (HeightPoints - by) * dipScale),
            270 => new PdfPoint(by * dipScale, (WidthPoints - bx) * dipScale),
            _ => new PdfPoint(bx * dipScale, by * dipScale)
        };
    }

    public PdfPoint DipToPdf(double dipX, double dipY, int userRotationDeltaDegrees, double dipScale)
    {
        double rx = dipX / dipScale;
        double ry = dipY / dipScale;

        int rot = NormalizeDelta(userRotationDeltaDegrees);
        (double bx, double by) = rot switch
        {
            90 => (ry, HeightPoints - rx),
            180 => (WidthPoints - rx, HeightPoints - ry),
            270 => (WidthPoints - ry, rx),
            _ => (rx, ry)
        };

        double dx = bx - OriginX;
        double dy = by - OriginY;
        double det = AxisXx * AxisYy - AxisYx * AxisXy;
        if (Math.Abs(det) < 1e-9)
        {
            return new PdfPoint(bx, HeightPoints - by);
        }

        double pdfX = (AxisYy * dx - AxisYx * dy) / det;
        double pdfY = (-AxisXy * dx + AxisXx * dy) / det;
        return new PdfPoint(pdfX, pdfY);
    }

    public PdfRect PdfRectToDipRect(PdfRect pdfRect, int userRotationDeltaDegrees, double dipScale)
    {
        PdfPoint p1 = PdfToDip(pdfRect.Left, pdfRect.Top, userRotationDeltaDegrees, dipScale);
        PdfPoint p2 = PdfToDip(pdfRect.Right, pdfRect.Bottom, userRotationDeltaDegrees, dipScale);
        return new PdfRect(
            Math.Min(p1.X, p2.X),
            Math.Min(p1.Y, p2.Y),
            Math.Max(p1.X, p2.X),
            Math.Max(p1.Y, p2.Y));
    }

    public PdfRect DipRectToPdfRect(PdfRect dipRect, int userRotationDeltaDegrees, double dipScale)
    {
        PdfPoint p1 = DipToPdf(dipRect.MinX, dipRect.MinY, userRotationDeltaDegrees, dipScale);
        PdfPoint p2 = DipToPdf(dipRect.MaxX, dipRect.MaxY, userRotationDeltaDegrees, dipScale);
        return new PdfRect(
            Math.Min(p1.X, p2.X),
            Math.Max(p1.Y, p2.Y),
            Math.Max(p1.X, p2.X),
            Math.Min(p1.Y, p2.Y));
    }
}
