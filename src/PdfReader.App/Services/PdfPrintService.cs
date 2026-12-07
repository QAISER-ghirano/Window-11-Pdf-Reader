using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Printing;
using PdfReader.Core.Pdfium;
using System.Runtime.InteropServices.WindowsRuntime;
using Windows.Graphics.Printing;
using Windows.Graphics.Printing.OptionDetails;
using WinRT.Interop;

namespace PdfReader.App.Services;

/// <summary>
/// Integrates native Windows 11 Print UI (PrintManagerInterop) with PDFium high-DPI
/// page rendering, custom page ranges, orientation, scaling, and annotation toggling.
/// </summary>
public sealed class PdfPrintService : IDisposable
{
    private const string OptionPageRangeMode = "PageRangeMode";
    private const string OptionCustomRange = "CustomPageRange";
    private const string OptionScalingMode = "ScalingMode";
    private const string OptionIncludeAnnotations = "IncludeAnnotations";

    private readonly Window _window;
    private readonly Func<PdfDocumentSession?> _getSession;
    private readonly Func<int> _getCurrentPageOneBased;
    private readonly Func<string> _getDocumentTitle;

    private PrintManager? _printManager;
    private PrintDocument? _printDocument;
    private IPrintDocumentSource? _printDocumentSource;

    private string _pageRangeMode = "All";
    private string _customRangeText = string.Empty;
    private string _scalingMode = "FitToPage";
    private bool _includeAnnotations = true;
    private List<int> _pagesToPrint = new();
    private bool _initialized;
    private bool _disposed;

    public PdfPrintService(
        Window window,
        Func<PdfDocumentSession?> getSession,
        Func<int> getCurrentPageOneBased,
        Func<string> getDocumentTitle)
    {
        _window = window;
        _getSession = getSession;
        _getCurrentPageOneBased = getCurrentPageOneBased;
        _getDocumentTitle = getDocumentTitle;
    }

    public void EnsureRegistered()
    {
        if (_initialized || _disposed)
        {
            return;
        }

        IntPtr hwnd = WindowNative.GetWindowHandle(_window);
        if (hwnd == IntPtr.Zero)
        {
            return;
        }

        try
        {
            _printManager = PrintManagerInterop.GetForWindow(hwnd);
            _printManager.PrintTaskRequested += OnPrintTaskRequested;

            _printDocument = new PrintDocument();
            _printDocumentSource = _printDocument.DocumentSource;
            _printDocument.Paginate += OnPaginate;
            _printDocument.GetPreviewPage += OnGetPreviewPage;
            _printDocument.AddPages += OnAddPages;

            _initialized = true;
        }
        catch (Exception ex)
        {
            System.Diagnostics.Debug.WriteLine($"PrintManager registration unavailable: {ex.Message}");
        }
    }

    public async Task ShowPrintDialogAsync()
    {
        EnsureRegistered();

        PdfDocumentSession? session = _getSession();
        if (session is null || !session.Permissions.CanPrint)
        {
            return;
        }

        IntPtr hwnd = WindowNative.GetWindowHandle(_window);
        if (hwnd != IntPtr.Zero)
        {
            await PrintManagerInterop.ShowPrintUIForWindowAsync(hwnd);
        }
    }

    private void OnPrintTaskRequested(PrintManager sender, PrintTaskRequestedEventArgs args)
    {
        PdfDocumentSession? session = _getSession();
        if (session is null || !session.Permissions.CanPrint)
        {
            return;
        }

        string title = string.IsNullOrWhiteSpace(_getDocumentTitle()) ? "PDF Document" : _getDocumentTitle();
        PrintTask task = args.Request.CreatePrintTask(title, sourceRequested =>
        {
            sourceRequested.SetSource(_printDocumentSource);
        });

        PrintTaskOptionDetails optionDetails = PrintTaskOptionDetails.GetFromPrintTaskOptions(task.Options);
        optionDetails.DisplayedOptions.Clear();
        optionDetails.DisplayedOptions.Add(StandardPrintTaskOptions.Copies);
        optionDetails.DisplayedOptions.Add(StandardPrintTaskOptions.Orientation);
        optionDetails.DisplayedOptions.Add(OptionPageRangeMode);
        optionDetails.DisplayedOptions.Add(OptionCustomRange);
        optionDetails.DisplayedOptions.Add(OptionScalingMode);
        optionDetails.DisplayedOptions.Add(OptionIncludeAnnotations);

        PrintCustomItemListOptionDetails rangeModeOption =
            optionDetails.CreateItemListOption(OptionPageRangeMode, "Pages");
        rangeModeOption.AddItem("All", "All pages");
        rangeModeOption.AddItem("Current", "Current page");
        rangeModeOption.AddItem("Custom", "Custom range");
        rangeModeOption.TrySetValue(_pageRangeMode);

        PrintCustomTextOptionDetails customRangeOption =
            optionDetails.CreateTextOption(OptionCustomRange, "Page range (e.g. 1-3, 5)");
        customRangeOption.TrySetValue(_customRangeText);

        PrintCustomItemListOptionDetails scalingOption =
            optionDetails.CreateItemListOption(OptionScalingMode, "Scale");
        scalingOption.AddItem("FitToPage", "Fit to printable area");
        scalingOption.AddItem("ActualSize", "Actual size (100%)");
        scalingOption.AddItem("ShrinkOversized", "Shrink oversized pages");
        scalingOption.TrySetValue(_scalingMode);

        PrintCustomItemListOptionDetails annotOption =
            optionDetails.CreateItemListOption(OptionIncludeAnnotations, "Annotations & forms");
        annotOption.AddItem("Include", "Include annotations");
        annotOption.AddItem("DocumentOnly", "Document content only");
        annotOption.TrySetValue(_includeAnnotations ? "Include" : "DocumentOnly");

        optionDetails.OptionChanged += OnPrintOptionChanged;
    }

    private void OnPrintOptionChanged(PrintTaskOptionDetails sender, PrintTaskOptionChangedEventArgs args)
    {
        string? optionId = args.OptionId as string;
        if (string.IsNullOrEmpty(optionId))
        {
            return;
        }

        if (sender.Options.TryGetValue(OptionPageRangeMode, out IPrintOptionDetails? rangeMode))
        {
            _pageRangeMode = rangeMode.Value?.ToString() ?? "All";
        }
        if (sender.Options.TryGetValue(OptionCustomRange, out IPrintOptionDetails? customRange))
        {
            _customRangeText = customRange.Value?.ToString() ?? string.Empty;
        }
        if (sender.Options.TryGetValue(OptionScalingMode, out IPrintOptionDetails? scaling))
        {
            _scalingMode = scaling.Value?.ToString() ?? "FitToPage";
        }
        if (sender.Options.TryGetValue(OptionIncludeAnnotations, out IPrintOptionDetails? annot))
        {
            _includeAnnotations = string.Equals(annot.Value?.ToString(), "Include", StringComparison.OrdinalIgnoreCase);
        }

        _window.DispatcherQueue.TryEnqueue(() => _printDocument?.InvalidatePreview());
    }

    private void OnPaginate(object sender, PaginateEventArgs e)
    {
        PdfDocumentSession? session = _getSession();
        if (session is null || _printDocument is null)
        {
            _pagesToPrint = new List<int>();
            _printDocument?.SetPreviewPageCount(0, PreviewPageCountType.Final);
            return;
        }

        _pagesToPrint = ResolvePageIndices(session.PageCount, _getCurrentPageOneBased(), _pageRangeMode, _customRangeText);
        _printDocument.SetPreviewPageCount(Math.Max(1, _pagesToPrint.Count), PreviewPageCountType.Final);
    }

    private void OnGetPreviewPage(object sender, GetPreviewPageEventArgs e)
    {
        if (_printDocument is null)
        {
            return;
        }

        UIElement element = BuildPrintPageVisual(e.PageNumber - 1, dpi: 120);
        _printDocument.SetPreviewPage(e.PageNumber, element);
    }

    private void OnAddPages(object sender, AddPagesEventArgs e)
    {
        if (_printDocument is null)
        {
            return;
        }

        PdfDocumentSession? session = _getSession();
        if (session is not null)
        {
            int dpi = session.Permissions.CanPrintHighQuality ? 200 : 120;
            for (int i = 0; i < _pagesToPrint.Count; i++)
            {
                UIElement element = BuildPrintPageVisual(i, dpi);
                _printDocument.AddPage(element);
            }
        }

        _printDocument.AddPagesComplete();
    }

    private UIElement BuildPrintPageVisual(int printListIndex, int dpi)
    {
        PdfDocumentSession? session = _getSession();
        if (session is null || printListIndex < 0 || printListIndex >= _pagesToPrint.Count)
        {
            return new Grid();
        }

        int pageIndex = _pagesToPrint[printListIndex];
        double scale = dpi / 72.0;

        // Render synchronously on background wait only inside print pipeline callback
        RenderedPageBuffer rendered = session.RenderPageAsync(
            pageIndex,
            scale,
            rotationDeltaDegrees: 0,
            darkModeInversion: false,
            includeAnnotations: _includeAnnotations,
            forPrinting: true,
            PdfWorkPriority.High).GetAwaiter().GetResult();

        var bitmap = new WriteableBitmap(rendered.PixelWidth, rendered.PixelHeight);
        using (Stream pixelStream = bitmap.PixelBuffer.AsStream())
        {
            pixelStream.Write(rendered.BgraPixels, 0, rendered.BgraPixels.Length);
        }
        bitmap.Invalidate();

        Stretch stretch = _scalingMode switch
        {
            "ActualSize" => Stretch.None,
            "ShrinkOversized" => Stretch.Uniform,
            _ => Stretch.Uniform
        };

        var image = new Image
        {
            Source = bitmap,
            Stretch = stretch,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center
        };

        if (_scalingMode == "ActualSize")
        {
            var pageInfo = session.Pages[pageIndex];
            image.Width = pageInfo.WidthPoints * (96.0 / 72.0);
            image.Height = pageInfo.HeightPoints * (96.0 / 72.0);
        }

        return new Grid
        {
            Background = new SolidColorBrush(Microsoft.UI.Colors.White),
            Children = { image }
        };
    }

    public static List<int> ResolvePageIndices(int totalPages, int currentPageOneBased, string mode, string customRange)
    {
        if (totalPages <= 0)
        {
            return new List<int>();
        }

        if (string.Equals(mode, "Current", StringComparison.OrdinalIgnoreCase))
        {
            return new List<int> { Math.Clamp(currentPageOneBased - 1, 0, totalPages - 1) };
        }

        if (string.Equals(mode, "Custom", StringComparison.OrdinalIgnoreCase) &&
            !string.IsNullOrWhiteSpace(customRange))
        {
            var result = new List<int>();
            var seen = new HashSet<int>();
            foreach (string part in customRange.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            {
                string[] bounds = part.Split('-', StringSplitOptions.TrimEntries);
                if (bounds.Length == 1 && int.TryParse(bounds[0], out int single))
                {
                    int idx = single - 1;
                    if (idx >= 0 && idx < totalPages && seen.Add(idx))
                    {
                        result.Add(idx);
                    }
                }
                else if (bounds.Length == 2 &&
                         int.TryParse(bounds[0], out int start) &&
                         int.TryParse(bounds[1], out int end))
                {
                    int step = start <= end ? 1 : -1;
                    for (int p = start; step > 0 ? p <= end : p >= end; p += step)
                    {
                        int idx = p - 1;
                        if (idx >= 0 && idx < totalPages && seen.Add(idx))
                        {
                            result.Add(idx);
                        }
                    }
                }
            }

            if (result.Count > 0)
            {
                return result;
            }
        }

        return Enumerable.Range(0, totalPages).ToList();
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        if (_printManager is not null)
        {
            _printManager.PrintTaskRequested -= OnPrintTaskRequested;
        }
        if (_printDocument is not null)
        {
            _printDocument.Paginate -= OnPaginate;
            _printDocument.GetPreviewPage -= OnGetPreviewPage;
            _printDocument.AddPages -= OnAddPages;
        }
    }
}
