namespace PdfReader.Core.Models;

public readonly record struct PdfPoint(double X, double Y);

public readonly record struct PdfSize(double Width, double Height);

public readonly record struct PdfRect(double Left, double Top, double Right, double Bottom)
{
    public double Width => Math.Abs(Right - Left);
    public double Height => Math.Abs(Top - Bottom);

    public double MinX => Math.Min(Left, Right);
    public double MaxX => Math.Max(Left, Right);
    public double MinY => Math.Min(Top, Bottom);
    public double MaxY => Math.Max(Top, Bottom);

    public bool Contains(double x, double y, double tolerance = 0) =>
        x >= MinX - tolerance && x <= MaxX + tolerance &&
        y >= MinY - tolerance && y <= MaxY + tolerance;

    public bool Intersects(PdfRect other) =>
        MinX <= other.MaxX && MaxX >= other.MinX &&
        MinY <= other.MaxY && MaxY >= other.MinY;

    public PdfRect Normalized() => new(MinX, MaxY, MaxX, MinY);
}

public enum PageViewMode
{
    SinglePage = 0,
    TwoPage = 1,
    TwoPageWithCover = 2
}

public enum ZoomMode
{
    Custom = 0,
    FitToWidth = 1,
    FitToPage = 2
}

public enum AppThemeMode
{
    System = 0,
    Light = 1,
    Dark = 2
}
