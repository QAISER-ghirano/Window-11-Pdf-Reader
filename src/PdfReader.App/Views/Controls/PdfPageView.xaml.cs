using Microsoft.UI;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using PdfReader.App.Services;
using PdfReader.App.ViewModels;
using PdfReader.App.Views.Dialogs;
using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using PdfReader.Core.Services;
using System.Runtime.InteropServices.WindowsRuntime;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;
using Windows.UI;
using Windows.UI.Core;

namespace PdfReader.App.Views.Controls;

public sealed partial class PdfPageView : UserControl
{
    private PdfTabViewModel? _viewModel;
    private int _pageIndex = -1;
    private double _zoomScale = 1.0;
    private double _dipWidth;
    private double _dipHeight;
    private CancellationTokenSource? _renderCts;
    private PageTextLayout? _cachedTextLayout;
    private Task<PageTextLayout>? _textLayoutTask;
    private List<PdfAnnotationModel> _annotations = new();
    private List<PdfFormFieldModel> _formFields = new();

    // Pointer selection / ink / erase / FreeText tracking
    private bool _isPointerDown;
    private uint _activePointerId;
    private PdfPoint _dragStartPdfPt;
    private PdfPoint _dragCurrentPdfPt;
    private int _selectionAnchorChar = -1;
    private int _selectionEndChar = -1;
    private string _selectedText = string.Empty;
    private IReadOnlyList<PdfRect> _selectionRects = Array.Empty<PdfRect>();
    private readonly List<InkStrokePoint> _liveInkPoints = new();
    private Polyline? _liveInkPolyline;
    private bool _isDrawingFreehandHighlight;
    private bool _isDrawingShape;
    private PdfPoint _shapeStartPdfPt;
    private PdfPoint _shapeEndPdfPt;
    private readonly List<UIElement> _liveShapeElements = new();
    private readonly HashSet<Guid> _erasedDuringDrag = new();
    private Guid? _pendingFocusFreeTextId;
    private Guid? _selectedShapeId;
    private FreeTextAnnotationModel? _activeFreeTextModel;
    private readonly Dictionary<Guid, (Grid Container, TextBox Box, Border FloatingToolbar, Thumb ResizeThumb, FreeTextAnnotationModel Model, bool Inverted)> _freeTextControls = new();
    private readonly List<FrameworkElement> _nonShapeInteractiveElements = new();
    private readonly Dictionary<Guid, FrameworkElement> _shapeInteractiveElements = new();

    // Blinking Caret Browsing timer
    private readonly DispatcherTimer _caretBlinkTimer;
    private Rectangle? _caretVisual;
    private bool _caretBlinkVisible = true;
    private int _lastRenderedRevision = -1;
    private int _lastRenderedZoomBucket = -1;
    private int _lastRenderedRotation = -1;
    private bool _lastRenderedDarkMode;
    private long _renderGeneration;

    public int PageIndex => _pageIndex;
    public bool HasFocusedFreeText => _activeFreeTextModel is not null && !_activeFreeTextModel.IsDeleted;

    public event EventHandler<int>? ReadAloudFromPageRequested;
    public event EventHandler<(int PageIndex, PdfPoint PdfPos)>? PasteImageAtPointRequested;

    public PdfPageView()
    {
        InitializeComponent();
        _caretBlinkTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(530) };
        _caretBlinkTimer.Tick += (_, _) =>
        {
            _caretBlinkVisible = !_caretBlinkVisible;
            if (_caretVisual is not null)
            {
                _caretVisual.Opacity = _caretBlinkVisible ? 1.0 : 0.0;
            }
        };
        Unloaded += (_, _) =>
        {
            _renderGeneration++;
            CancelAndDisposeRenderCts();
            _caretBlinkTimer.Stop();
        };
    }

    private void CancelAndDisposeRenderCts()
    {
        CancellationTokenSource? cts = _renderCts;
        _renderCts = null;
        if (cts is not null)
        {
            try { cts.Cancel(); } catch (ObjectDisposedException) { }
            try { cts.Dispose(); } catch (ObjectDisposedException) { }
        }
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new PdfPageAutomationPeer(this);

    public string GetAccessiblePageText() => _cachedTextLayout?.FullText ?? $"Page {_pageIndex + 1}";

    public async void Bind(PdfTabViewModel viewModel, int pageIndex, double zoomScale, double dipWidth, double dipHeight)
    {
        try
        {
            bool pageChanged = _viewModel != viewModel || _pageIndex != pageIndex;
            _viewModel = viewModel;
            _pageIndex = pageIndex;
            _zoomScale = zoomScale;
            _dipWidth = dipWidth;
            _dipHeight = dipHeight;

            Width = dipWidth;
            Height = dipHeight;
            PageRootGrid.Width = dipWidth;
            PageRootGrid.Height = dipHeight;
            PageRootGrid.Background = new SolidColorBrush(
                viewModel.DarkModePageInversion ? Color.FromArgb(255, 27, 27, 27) : Colors.White);

            if (pageChanged)
            {
                _cachedTextLayout = null;
                _textLayoutTask = null;
                _selectedText = string.Empty;
                _selectionRects = Array.Empty<PdfRect>();
                _activeFreeTextModel = null;
                _selectedShapeId = null;
                _freeTextControls.Clear();
                _nonShapeInteractiveElements.Clear();
                _shapeInteractiveElements.Clear();
                _lastRenderedRevision = -1;
                PageBitmapImage.Source = null;
            }

            OnActiveToolChanged();
            _ = EnsureTextLayoutLoadedAsync();

            await RefreshRenderAsync();
            await RefreshOverlaysAsync();
        }
        catch (OperationCanceledException)
        {
            // Superseded by newer layout/scroll pass
        }
        catch (ObjectDisposedException)
        {
            // Session or CTS disposed during tab close/move
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("PdfPageView.Bind", ex);
        }
    }

    public void OnActiveToolChanged()
    {
        PdfAnnotationTool tool = _viewModel?.ActiveTool ?? PdfAnnotationTool.Cursor;
        bool isShapeMode = tool is PdfAnnotationTool.ShapeRectangle or PdfAnnotationTool.ShapeEllipse or PdfAnnotationTool.ShapeArrow;
        InteractiveWidgetsCanvas.IsHitTestVisible = tool == PdfAnnotationTool.Cursor || isShapeMode;

        foreach (FrameworkElement el in _nonShapeInteractiveElements)
        {
            el.IsHitTestVisible = tool == PdfAnnotationTool.Cursor;
        }
        foreach (KeyValuePair<Guid, FrameworkElement> kv in _shapeInteractiveElements)
        {
            kv.Value.IsHitTestVisible = tool == PdfAnnotationTool.Cursor ||
                                        (isShapeMode && _selectedShapeId == kv.Key);
        }

        PointerOverlay.ManipulationMode = tool is PdfAnnotationTool.Highlight or PdfAnnotationTool.Draw or PdfAnnotationTool.Erase or
            PdfAnnotationTool.ShapeRectangle or PdfAnnotationTool.ShapeEllipse or PdfAnnotationTool.ShapeArrow
            ? ManipulationModes.None
            : ManipulationModes.System;

        ProtectedCursor = tool switch
        {
            PdfAnnotationTool.Highlight => (_viewModel?.IsFreehandHighlighter == true)
                ? InputSystemCursor.Create(InputSystemCursorShape.Cross)
                : InputSystemCursor.Create(InputSystemCursorShape.IBeam),
            PdfAnnotationTool.AddText => InputSystemCursor.Create(InputSystemCursorShape.IBeam),
            PdfAnnotationTool.Draw or PdfAnnotationTool.Erase or PdfAnnotationTool.AddNote or
                PdfAnnotationTool.ShapeRectangle or PdfAnnotationTool.ShapeEllipse or PdfAnnotationTool.ShapeArrow
                => InputSystemCursor.Create(InputSystemCursorShape.Cross),
            _ => null
        };

        RedrawSelectionAndCaret();
    }

    public async Task ForceReRenderAsync()
    {
        _lastRenderedRevision = -1;
        await RefreshRenderAsync();
    }

    private Task<PageTextLayout?> EnsureTextLayoutLoadedAsync()
    {
        if (_cachedTextLayout is not null)
        {
            return Task.FromResult<PageTextLayout?>(_cachedTextLayout);
        }

        if (_viewModel?.Session is null || _pageIndex < 0)
        {
            return Task.FromResult<PageTextLayout?>(null);
        }

        PdfDocumentSession session = _viewModel.Session;
        int pageIdx = _pageIndex;

        _textLayoutTask ??= PdfTextLayoutService.GetPageTextLayoutAsync(session, pageIdx);
        return WaitForTextLayoutAsync(_textLayoutTask, session, pageIdx);
    }

    private async Task<PageTextLayout?> WaitForTextLayoutAsync(
        Task<PageTextLayout> task,
        PdfDocumentSession session,
        int pageIdx)
    {
        try
        {
            PageTextLayout layout = await task;
            if (_viewModel?.Session == session && _pageIndex == pageIdx)
            {
                _cachedTextLayout = layout;
                return layout;
            }
        }
        catch
        {
            // Page recycled or session closed
        }
        return null;
    }

    public bool TryHighlightCurrentSelection()
    {
        if (_viewModel is null || !_viewModel.CanAnnotate || _selectionRects.Count == 0)
        {
            return false;
        }

        var hl = new HighlightAnnotationModel
        {
            PageIndex = _pageIndex,
            QuadRects = _selectionRects.ToList(),
            Color = _viewModel.HighlightColor,
            Opacity = _viewModel.HighlightOpacity
        };
        _selectionRects = Array.Empty<PdfRect>();
        _selectedText = string.Empty;
        RedrawSelectionAndCaret();
        _viewModel.AddAnnotationWithUndo(hl);
        return true;
    }

    public void ApplyStyleToFocusedFreeText()
    {
        if (_viewModel is null ||
            _activeFreeTextModel is null ||
            _activeFreeTextModel.IsDeleted ||
            !_freeTextControls.TryGetValue(_activeFreeTextModel.Id, out var entry))
        {
            return;
        }

        _viewModel.HideSavedAnnotationLive(_activeFreeTextModel);
        entry.Box.Opacity = 1.0;
        _viewModel.UpdateFreeTextStyle(
            _activeFreeTextModel,
            _viewModel.FreeTextFontSize,
            _viewModel.FreeTextColor,
            _viewModel.FreeTextLineSpacing);

        ApplyFreeTextVisualStyle(entry.Box, _activeFreeTextModel, entry.Inverted);
    }

    public async Task RefreshOverlaysAsync()
    {
        if (_viewModel?.Session is null || _pageIndex < 0)
        {
            return;
        }

        _annotations = await _viewModel.GetPageAnnotationsAsync(_pageIndex);
        _formFields = await _viewModel.GetPageFormFieldsAsync(_pageIndex);

        OnActiveToolChanged();

        RedrawSearchHighlights();
        RedrawReadAloudHighlights();
        RedrawSelectionAndCaret();
        RedrawAnnotationsAndWidgets();
    }

    private async Task RefreshRenderAsync()
    {
        if (_viewModel?.RenderCache is null || _viewModel.Session is null || _pageIndex < 0)
        {
            return;
        }

        double dpiScale = XamlRoot?.RasterizationScale ?? 1.0;
        double targetRenderScale = _zoomScale * dpiScale;
        int zoomBucket = Math.Max(10, (int)Math.Round(targetRenderScale * 100.0));
        int rot = PdfPageInfo.NormalizeDelta(_viewModel.UserRotationDeltaDegrees);
        bool dark = _viewModel.DarkModePageInversion;
        int rev = _viewModel.DocumentRevision;

        if (_lastRenderedRevision == rev &&
            _lastRenderedZoomBucket == zoomBucket &&
            _lastRenderedRotation == rot &&
            _lastRenderedDarkMode == dark &&
            PageBitmapImage.Source is not null)
        {
            return;
        }

        long gen = ++_renderGeneration;
        CancelAndDisposeRenderCts();
        var cts = new CancellationTokenSource();
        _renderCts = cts;
        CancellationToken token = cts.Token;

        LoadingRing.IsActive = PageBitmapImage.Source is null;
        try
        {
            RenderedPageBuffer rendered = await _viewModel.RenderCache.GetOrRenderPageAsync(
                _pageIndex,
                targetRenderScale,
                rot,
                dark,
                rev,
                PdfWorkPriority.High,
                token);

            if (gen != _renderGeneration || token.IsCancellationRequested)
            {
                return;
            }

            var wb = new WriteableBitmap(rendered.PixelWidth, rendered.PixelHeight);
            using (Stream stream = wb.PixelBuffer.AsStream())
            {
                stream.Write(rendered.BgraPixels, 0, rendered.BgraPixels.Length);
            }
            wb.Invalidate();

            if (gen != _renderGeneration || token.IsCancellationRequested)
            {
                return;
            }

            PageBitmapImage.Source = wb;
            _lastRenderedRevision = rev;
            _lastRenderedZoomBucket = zoomBucket;
            _lastRenderedRotation = rot;
            _lastRenderedDarkMode = dark;

            if (_pageIndex == 0 && rot == 0 && !dark && !string.IsNullOrWhiteSpace(_viewModel.FilePath))
            {
                PdfLibraryIndexService.Shared.SaveWarmRenderedPage(_viewModel.FilePath, zoomBucket, rendered);
            }
        }
        catch (OperationCanceledException)
        {
            // Superseded by newer zoom or scroll recycle
        }
        catch (ObjectDisposedException)
        {
            // Session or CTS disposed during tab move/close
        }
        finally
        {
            if (gen == _renderGeneration)
            {
                LoadingRing.IsActive = false;
            }
        }
    }

    private PdfPageInfo? GetPageInfo()
    {
        if (_viewModel?.Session is null || _pageIndex < 0 || _pageIndex >= _viewModel.Session.Pages.Count)
        {
            return null;
        }
        return _viewModel.Session.Pages[_pageIndex];
    }

    public void RedrawSearchHighlights()
    {
        SearchHighlightCanvas.Children.Clear();
        if (_viewModel is null || GetPageInfo() is not { } pageInfo)
        {
            return;
        }

        IReadOnlyList<SearchMatch> matches = _viewModel.GetMatchesForPage(_pageIndex);
        SearchMatch? active = _viewModel.ActiveMatch;

        foreach (SearchMatch match in matches)
        {
            bool isActive = active == match;
            var fill = new SolidColorBrush(isActive
                ? Color.FromArgb(140, 255, 109, 0)
                : Color.FromArgb(95, 255, 213, 79));

            foreach (PdfRect rect in match.Rects)
            {
                AddCanvasRect(SearchHighlightCanvas, pageInfo, rect, fill);
            }
        }
    }

    public void RedrawReadAloudHighlights()
    {
        ReadAloudCanvas.Children.Clear();
        if (_viewModel is null || GetPageInfo() is not { } pageInfo)
        {
            return;
        }

        ReadAloudViewModel ra = _viewModel.ReadAloud;
        if (!ra.IsActive || ra.CurrentPageIndex != _pageIndex)
        {
            return;
        }

        var sentenceBrush = new SolidColorBrush(Color.FromArgb(42, 0, 120, 212));
        foreach (PdfRect rect in ra.ActiveSentenceRects)
        {
            AddCanvasRect(ReadAloudCanvas, pageInfo, rect, sentenceBrush);
        }

        var wordBrush = new SolidColorBrush(Color.FromArgb(120, 0, 120, 212));
        var wordStroke = new SolidColorBrush(Color.FromArgb(200, 0, 90, 158));
        foreach (PdfRect rect in ra.ActiveWordRects)
        {
            Rectangle r = AddCanvasRect(ReadAloudCanvas, pageInfo, rect, wordBrush);
            r.Stroke = wordStroke;
            r.StrokeThickness = 1;
            r.RadiusX = 2;
            r.RadiusY = 2;
        }
    }

    public void RedrawSelectionAndCaret()
    {
        SelectionAndCaretCanvas.Children.Clear();
        _caretVisual = null;
        _caretBlinkTimer.Stop();

        if (_viewModel is null || GetPageInfo() is not { } pageInfo)
        {
            return;
        }

        Brush selBrush = _viewModel.ActiveTool == PdfAnnotationTool.Highlight
            ? new SolidColorBrush(Color.FromArgb(
                (byte)Math.Clamp(Math.Round(_viewModel.HighlightOpacity * 255.0), 40, 235),
                _viewModel.HighlightColor.R,
                _viewModel.HighlightColor.G,
                _viewModel.HighlightColor.B))
            : new SolidColorBrush(Color.FromArgb(80, 0, 120, 212));

        foreach (PdfRect rect in _selectionRects)
        {
            AddCanvasRect(SelectionAndCaretCanvas, pageInfo, rect, selBrush);
        }

        if (_viewModel.IsCaretBrowsingEnabled &&
            _viewModel.ActiveCaret is { } caret &&
            caret.PageIndex == _pageIndex &&
            caret.CharBounds.Height > 0)
        {
            PdfRect dipRect = pageInfo.PdfRectToDipRect(
                caret.CharBounds,
                _viewModel.UserRotationDeltaDegrees,
                _zoomScale);

            var bar = new Rectangle
            {
                Width = 2,
                Height = Math.Max(14, dipRect.Height),
                Fill = new SolidColorBrush(Color.FromArgb(255, 0, 120, 212))
            };
            Canvas.SetLeft(bar, dipRect.MinX);
            Canvas.SetTop(bar, dipRect.MinY);
            SelectionAndCaretCanvas.Children.Add(bar);
            _caretVisual = bar;
            _caretBlinkVisible = true;
            _caretBlinkTimer.Start();
        }
    }

    private void RedrawAnnotationsAndWidgets()
    {
        AnnotationInkCanvas.Children.Clear();
        InteractiveWidgetsCanvas.Children.Clear();
        _freeTextControls.Clear();
        _nonShapeInteractiveElements.Clear();
        _shapeInteractiveElements.Clear();

        if (_viewModel is null || GetPageInfo() is not { } pageInfo)
        {
            return;
        }

        int rot = _viewModel.UserRotationDeltaDegrees;

        foreach (PdfAnnotationModel annot in _annotations)
        {
            if (annot.IsDeleted)
            {
                continue;
            }

            switch (annot)
            {
                case HighlightAnnotationModel highlight:
                    if (highlight.IsNew || highlight.IsModified)
                    {
                        byte alpha = (byte)Math.Clamp(Math.Round(highlight.Opacity * 255.0), 40, 235);
                        var hlBrush = new SolidColorBrush(Color.FromArgb(alpha, highlight.Color.R, highlight.Color.G, highlight.Color.B));
                        foreach (PdfRect q in highlight.QuadRects)
                        {
                            AddCanvasRect(AnnotationInkCanvas, pageInfo, q, hlBrush);
                        }
                    }
                    if (!string.IsNullOrWhiteSpace(highlight.LinkedComment))
                    {
                        PdfRect box = highlight.GetBoundingBox();
                        AddStickyNotePin(pageInfo, box.MaxX, box.MaxY, highlight.Color, highlight.LinkedComment,
                            updated =>
                            {
                                highlight.LinkedComment = updated;
                                highlight.IsModified = true;
                                _viewModel.MarkDirtyAndNotifyPage(_pageIndex);
                            },
                            () => _viewModel.DeleteAnnotationWithUndo(highlight));
                    }
                    break;

                case InkAnnotationModel ink:
                    if (ink.IsNew || ink.IsModified)
                    {
                        var inkBrush = new SolidColorBrush(Color.FromArgb(ink.Color.A, ink.Color.R, ink.Color.G, ink.Color.B));
                        foreach (List<InkStrokePoint> stroke in ink.Strokes)
                        {
                            if (stroke.Count == 0)
                            {
                                continue;
                            }

                            var poly = new Polyline
                            {
                                Stroke = inkBrush,
                                StrokeThickness = Math.Max(1.0, ink.StrokeWidth * _zoomScale),
                                StrokeLineJoin = PenLineJoin.Round,
                                StrokeStartLineCap = PenLineCap.Round,
                                StrokeEndLineCap = PenLineCap.Round
                            };
                            foreach (InkStrokePoint pt in stroke)
                            {
                                PdfPoint dipPt = pageInfo.PdfToDip(pt.X, pt.Y, rot, _zoomScale);
                                poly.Points.Add(new Windows.Foundation.Point(dipPt.X, dipPt.Y));
                            }
                            AnnotationInkCanvas.Children.Add(poly);
                        }
                    }
                    break;

                case FreeTextAnnotationModel freeText:
                    AddFreeTextControl(pageInfo, freeText);
                    break;

                case StickyNoteAnnotationModel note:
                    AddStickyNotePin(pageInfo, note.X, note.Y, note.Color, note.Text,
                        updated =>
                        {
                            note.Text = updated;
                            note.IsModified = true;
                            _viewModel.MarkDirtyAndNotifyPage(_pageIndex);
                        },
                        () => _viewModel.DeleteAnnotationWithUndo(note),
                        openInitially: note.IsOpen,
                        onCloseInitial: () => note.IsOpen = false);
                    break;

                case ShapeAnnotationModel shape:
                    AddShapeInteractiveControl(pageInfo, shape);
                    break;

                case ImageAnnotationModel image:
                    AddImageControl(pageInfo, image);
                    break;
            }
        }

        // AcroForm interactive widget overlays
        foreach (PdfFormFieldModel field in _formFields)
        {
            AddFormFieldControl(pageInfo, field);
        }

        OnActiveToolChanged();
    }

    private List<UIElement> RenderShapeToCanvas(Canvas canvas, PdfPageInfo pageInfo, ShapeAnnotationModel shape)
    {
        var created = new List<UIElement>();
        int rot = _viewModel?.UserRotationDeltaDegrees ?? 0;
        byte strokeAlpha = (byte)Math.Clamp(Math.Round(shape.Opacity * shape.StrokeColor.A), 25, 255);
        var strokeBrush = new SolidColorBrush(Color.FromArgb(strokeAlpha, shape.StrokeColor.R, shape.StrokeColor.G, shape.StrokeColor.B));
        Brush? fillBrush = shape.FillColor is { A: > 0 } fill
            ? new SolidColorBrush(Color.FromArgb(
                (byte)Math.Clamp(Math.Round(shape.Opacity * fill.A), 18, 230),
                fill.R,
                fill.G,
                fill.B))
            : null;

        double thickness = Math.Max(1.0, shape.StrokeWidth * _zoomScale);

        if (shape.Kind == PdfShapeKind.Arrow)
        {
            PdfPoint dStart = pageInfo.PdfToDip(shape.StartPoint.X, shape.StartPoint.Y, rot, _zoomScale);
            PdfPoint dEnd = pageInfo.PdfToDip(shape.EndPoint.X, shape.EndPoint.Y, rot, _zoomScale);
            (PdfPoint wingLPdf, PdfPoint wingRPdf) = ShapeAnnotationModel.BuildArrowHeadPoints(shape.StartPoint, shape.EndPoint, shape.StrokeWidth);
            PdfPoint dWingL = pageInfo.PdfToDip(wingLPdf.X, wingLPdf.Y, rot, _zoomScale);
            PdfPoint dWingR = pageInfo.PdfToDip(wingRPdf.X, wingRPdf.Y, rot, _zoomScale);

            var shaft = new Line
            {
                X1 = dStart.X,
                Y1 = dStart.Y,
                X2 = dEnd.X,
                Y2 = dEnd.Y,
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round
            };
            canvas.Children.Add(shaft);
            created.Add(shaft);

            var head = new Polyline
            {
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                StrokeLineJoin = PenLineJoin.Round,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round
            };
            head.Points.Add(new Windows.Foundation.Point(dWingL.X, dWingL.Y));
            head.Points.Add(new Windows.Foundation.Point(dEnd.X, dEnd.Y));
            head.Points.Add(new Windows.Foundation.Point(dWingR.X, dWingR.Y));
            canvas.Children.Add(head);
            created.Add(head);
            return created;
        }

        PdfRect dip = pageInfo.PdfRectToDipRect(shape.ShapeBounds, rot, _zoomScale);
        Shape visual = shape.Kind == PdfShapeKind.Ellipse
            ? new Ellipse
            {
                Width = Math.Max(2, dip.Width),
                Height = Math.Max(2, dip.Height),
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                Fill = fillBrush
            }
            : new Rectangle
            {
                Width = Math.Max(2, dip.Width),
                Height = Math.Max(2, dip.Height),
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                Fill = fillBrush
            };
        Canvas.SetLeft(visual, dip.MinX);
        Canvas.SetTop(visual, dip.MinY);
        canvas.Children.Add(visual);
        created.Add(visual);
        return created;
    }

    private void AddShapeInteractiveControl(PdfPageInfo pageInfo, ShapeAnnotationModel shape)
    {
        if (_viewModel is null)
        {
            return;
        }

        int rot = _viewModel.UserRotationDeltaDegrees;
        byte strokeAlpha = (byte)Math.Clamp(Math.Round(shape.Opacity * shape.StrokeColor.A), 25, 255);
        var strokeBrush = new SolidColorBrush(Color.FromArgb(strokeAlpha, shape.StrokeColor.R, shape.StrokeColor.G, shape.StrokeColor.B));
        Brush? fillBrush = shape.FillColor is { A: > 0 } fill
            ? new SolidColorBrush(Color.FromArgb(
                (byte)Math.Clamp(Math.Round(shape.Opacity * fill.A), 18, 230),
                fill.R,
                fill.G,
                fill.B))
            : null;
        double thickness = Math.Max(1.0, shape.StrokeWidth * _zoomScale);
        bool showVisual = shape.IsNew || shape.IsModified;

        var accentBrush = new SolidColorBrush(Color.FromArgb(220, 0, 120, 212));
        var softAccentBrush = new SolidColorBrush(Color.FromArgb(140, 0, 120, 212));
        var whiteBrush = new SolidColorBrush(Colors.White);
        var transparentBrush = new SolidColorBrush(Colors.Transparent);

        if (shape.Kind == PdfShapeKind.Arrow)
        {
            PdfPoint dStart = pageInfo.PdfToDip(shape.StartPoint.X, shape.StartPoint.Y, rot, _zoomScale);
            PdfPoint dEnd = pageInfo.PdfToDip(shape.EndPoint.X, shape.EndPoint.Y, rot, _zoomScale);

            const double pad = 22.0;
            double boxLeft = Math.Min(dStart.X, dEnd.X) - pad;
            double boxTop = Math.Min(dStart.Y, dEnd.Y) - pad;
            double boxW = Math.Max(44.0, Math.Abs(dEnd.X - dStart.X) + pad * 2.0);
            double boxH = Math.Max(44.0, Math.Abs(dEnd.Y - dStart.Y) + pad * 2.0);

            var arrowCanvas = new Canvas
            {
                Width = boxW,
                Height = boxH,
                Background = null
            };
            Canvas.SetLeft(arrowCanvas, boxLeft);
            Canvas.SetTop(arrowCanvas, boxTop);

            // Visual shaft + arrowhead
            var shaftLine = new Line
            {
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
                Opacity = showVisual ? 1.0 : 0.0,
                IsHitTestVisible = false
            };
            var headPoly = new Polyline
            {
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                StrokeLineJoin = PenLineJoin.Round,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
                Opacity = showVisual ? 1.0 : 0.0,
                IsHitTestVisible = false
            };

            // Wide invisible hit-target along shaft for effortless drag-to-move
            var hitLine = new Line
            {
                Stroke = new SolidColorBrush(Color.FromArgb(1, 0, 0, 0)),
                StrokeThickness = Math.Max(18.0, thickness + 12.0),
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round
            };
            ToolTipService.SetToolTip(hitLine, "Drag to move arrow");

            // Circular start & end drag knobs
            Thumb CreateArrowKnob(string tip)
            {
                var knob = new Thumb
                {
                    Width = 12,
                    Height = 12,
                    Background = whiteBrush,
                    BorderBrush = accentBrush,
                    BorderThickness = new Thickness(2),
                    CornerRadius = new CornerRadius(6),
                    Opacity = 0.0
                };
                ToolTipService.SetToolTip(knob, tip);
                return knob;
            }

            Thumb startKnob = CreateArrowKnob("Drag tail to adjust arrow");
            Thumb endKnob = CreateArrowKnob("Drag arrowhead to adjust arrow");

            var delBtn = new Button
            {
                Content = new FontIcon { Glyph = "\uE711", FontSize = 9, Foreground = whiteBrush },
                Width = 20,
                Height = 20,
                MinWidth = 20,
                MinHeight = 20,
                Padding = new Thickness(0),
                CornerRadius = new CornerRadius(10),
                Background = new SolidColorBrush(Color.FromArgb(220, 196, 43, 28)),
                BorderBrush = whiteBrush,
                BorderThickness = new Thickness(1),
                Opacity = 0.0
            };
            ToolTipService.SetToolTip(delBtn, "Delete arrow");
            delBtn.Click += (_, _) => _viewModel.DeleteAnnotationWithUndo(shape);

            double curStartDipX = dStart.X;
            double curStartDipY = dStart.Y;
            double curEndDipX = dEnd.X;
            double curEndDipY = dEnd.Y;

            void LayoutArrowGeometry()
            {
                double bLeft = Canvas.GetLeft(arrowCanvas);
                double bTop = Canvas.GetTop(arrowCanvas);
                double lx1 = curStartDipX - bLeft;
                double ly1 = curStartDipY - bTop;
                double lx2 = curEndDipX - bLeft;
                double ly2 = curEndDipY - bTop;

                shaftLine.X1 = hitLine.X1 = lx1;
                shaftLine.Y1 = hitLine.Y1 = ly1;
                shaftLine.X2 = hitLine.X2 = lx2;
                shaftLine.Y2 = hitLine.Y2 = ly2;

                PdfPoint pStart = pageInfo.DipToPdf(curStartDipX, curStartDipY, rot, _zoomScale);
                PdfPoint pEnd = pageInfo.DipToPdf(curEndDipX, curEndDipY, rot, _zoomScale);
                (PdfPoint wL, PdfPoint wR) = ShapeAnnotationModel.BuildArrowHeadPoints(pStart, pEnd, shape.StrokeWidth);
                PdfPoint dwL = pageInfo.PdfToDip(wL.X, wL.Y, rot, _zoomScale);
                PdfPoint dwR = pageInfo.PdfToDip(wR.X, wR.Y, rot, _zoomScale);

                headPoly.Points.Clear();
                headPoly.Points.Add(new Windows.Foundation.Point(dwL.X - bLeft, dwL.Y - bTop));
                headPoly.Points.Add(new Windows.Foundation.Point(lx2, ly2));
                headPoly.Points.Add(new Windows.Foundation.Point(dwR.X - bLeft, dwR.Y - bTop));

                Canvas.SetLeft(startKnob, lx1 - 6);
                Canvas.SetTop(startKnob, ly1 - 6);
                Canvas.SetLeft(endKnob, lx2 - 6);
                Canvas.SetTop(endKnob, ly2 - 6);
                Canvas.SetLeft(delBtn, (lx1 + lx2) / 2.0 - 10);
                Canvas.SetTop(delBtn, Math.Min(ly1, ly2) - 22);
            }

            LayoutArrowGeometry();

            bool isHovered = false;
            bool isDragging = false;
            void UpdateArrowChrome()
            {
                bool show = isHovered || isDragging || _selectedShapeId == shape.Id;
                startKnob.Opacity = show ? 1.0 : 0.0;
                startKnob.IsHitTestVisible = show;
                endKnob.Opacity = show ? 1.0 : 0.0;
                endKnob.IsHitTestVisible = show;
                delBtn.Opacity = show ? 1.0 : 0.0;
                delBtn.IsHitTestVisible = show;
            }
            UpdateArrowChrome();

            arrowCanvas.PointerEntered += (_, _) => { isHovered = true; UpdateArrowChrome(); };
            arrowCanvas.PointerExited += (_, _) => { isHovered = false; UpdateArrowChrome(); };

            // Drag shaft to move entire arrow
            double dragLastX = 0, dragLastY = 0;
            PdfPoint startBeforeDrag = shape.StartPoint;
            PdfPoint endBeforeDrag = shape.EndPoint;
            hitLine.PointerPressed += (_, e) =>
            {
                if (!_viewModel.CanAnnotate) return;
                isDragging = true;
                _selectedShapeId = shape.Id;
                startBeforeDrag = shape.StartPoint;
                endBeforeDrag = shape.EndPoint;
                _viewModel.HideSavedAnnotationLive(shape);
                shaftLine.Opacity = 1.0;
                headPoly.Opacity = 1.0;
                Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
                dragLastX = pt.X;
                dragLastY = pt.Y;
                hitLine.CapturePointer(e.Pointer);
                UpdateArrowChrome();
                e.Handled = true;
            };
            hitLine.PointerMoved += (_, e) =>
            {
                if (!isDragging) return;
                Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
                double dx = pt.X - dragLastX;
                double dy = pt.Y - dragLastY;
                dragLastX = pt.X;
                dragLastY = pt.Y;
                curStartDipX = Math.Clamp(curStartDipX + dx, 2, _dipWidth - 2);
                curStartDipY = Math.Clamp(curStartDipY + dy, 2, _dipHeight - 2);
                curEndDipX = Math.Clamp(curEndDipX + dx, 2, _dipWidth - 2);
                curEndDipY = Math.Clamp(curEndDipY + dy, 2, _dipHeight - 2);
                Canvas.SetLeft(arrowCanvas, Canvas.GetLeft(arrowCanvas) + dx);
                Canvas.SetTop(arrowCanvas, Canvas.GetTop(arrowCanvas) + dy);
                e.Handled = true;
            };
            hitLine.PointerReleased += (_, e) =>
            {
                if (!isDragging) return;
                isDragging = false;
                hitLine.ReleasePointerCapture(e.Pointer);
                PdfPoint newStart = pageInfo.DipToPdf(curStartDipX, curStartDipY, rot, _zoomScale);
                PdfPoint newEnd = pageInfo.DipToPdf(curEndDipX, curEndDipY, rot, _zoomScale);
                _viewModel.UpdateShapeWithUndo(shape, startBeforeDrag, endBeforeDrag, newStart, newEnd, notifyOnInitialExecute: true);
                e.Handled = true;
            };

            // Endpoint knob drags
            void WireKnob(Thumb knob, bool isStartKnob)
            {
                PdfPoint knobOldStart = shape.StartPoint;
                PdfPoint knobOldEnd = shape.EndPoint;
                knob.DragStarted += (_, _) =>
                {
                    if (!_viewModel.CanAnnotate) return;
                    isDragging = true;
                    _selectedShapeId = shape.Id;
                    knobOldStart = shape.StartPoint;
                    knobOldEnd = shape.EndPoint;
                    _viewModel.HideSavedAnnotationLive(shape);
                    shaftLine.Opacity = 1.0;
                    headPoly.Opacity = 1.0;
                    UpdateArrowChrome();
                };
                knob.DragDelta += (_, e) =>
                {
                    if (!_viewModel.CanAnnotate) return;
                    if (isStartKnob)
                    {
                        curStartDipX = Math.Clamp(curStartDipX + e.HorizontalChange, 2, _dipWidth - 2);
                        curStartDipY = Math.Clamp(curStartDipY + e.VerticalChange, 2, _dipHeight - 2);
                    }
                    else
                    {
                        curEndDipX = Math.Clamp(curEndDipX + e.HorizontalChange, 2, _dipWidth - 2);
                        curEndDipY = Math.Clamp(curEndDipY + e.VerticalChange, 2, _dipHeight - 2);
                    }
                    LayoutArrowGeometry();
                };
                knob.DragCompleted += (_, _) =>
                {
                    isDragging = false;
                    PdfPoint newStart = pageInfo.DipToPdf(curStartDipX, curStartDipY, rot, _zoomScale);
                    PdfPoint newEnd = pageInfo.DipToPdf(curEndDipX, curEndDipY, rot, _zoomScale);
                    _viewModel.UpdateShapeWithUndo(shape, knobOldStart, knobOldEnd, newStart, newEnd, notifyOnInitialExecute: true);
                };
            }

            WireKnob(startKnob, isStartKnob: true);
            WireKnob(endKnob, isStartKnob: false);

            arrowCanvas.Children.Add(shaftLine);
            arrowCanvas.Children.Add(headPoly);
            arrowCanvas.Children.Add(hitLine);
            arrowCanvas.Children.Add(startKnob);
            arrowCanvas.Children.Add(endKnob);
            arrowCanvas.Children.Add(delBtn);

            InteractiveWidgetsCanvas.Children.Add(arrowCanvas);
            _shapeInteractiveElements[shape.Id] = arrowCanvas;
            return;
        }

        // Rectangle or Ellipse interactive movable & resizable shape
        PdfRect dip = pageInfo.PdfRectToDipRect(shape.ShapeBounds, rot, _zoomScale);
        double shapeW = Math.Max(14.0, dip.Width);
        double shapeH = Math.Max(14.0, dip.Height);

        var host = new Grid
        {
            Width = shapeW,
            Height = shapeH,
            Background = new SolidColorBrush(Color.FromArgb(1, 0, 0, 0))
        };
        Canvas.SetLeft(host, Math.Clamp(dip.MinX, 0, Math.Max(0, _dipWidth - shapeW)));
        Canvas.SetTop(host, Math.Clamp(dip.MinY, 0, Math.Max(0, _dipHeight - shapeH)));
        ToolTipService.SetToolTip(host, "Drag to move shape");

        Shape shapeVisual = shape.Kind == PdfShapeKind.Ellipse
            ? new Ellipse
            {
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                Fill = fillBrush,
                Opacity = showVisual ? 1.0 : 0.0,
                IsHitTestVisible = false
            }
            : new Rectangle
            {
                Stroke = strokeBrush,
                StrokeThickness = thickness,
                Fill = fillBrush,
                Opacity = showVisual ? 1.0 : 0.0,
                IsHitTestVisible = false
            };

        var selectionOutline = new Border
        {
            BorderBrush = softAccentBrush,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(2),
            Opacity = 0.0,
            IsHitTestVisible = false
        };

        var resizeThumb = new Thumb
        {
            Width = 12,
            Height = 12,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(0, 0, -5, -5),
            Background = whiteBrush,
            BorderBrush = accentBrush,
            BorderThickness = new Thickness(2),
            CornerRadius = new CornerRadius(6),
            Opacity = 0.0
        };
        ToolTipService.SetToolTip(resizeThumb, "Drag to resize (hold Shift for square/circle)");

        var deleteBtn = new Button
        {
            Content = new FontIcon { Glyph = "\uE711", FontSize = 9, Foreground = whiteBrush },
            Width = 20,
            Height = 20,
            MinWidth = 20,
            MinHeight = 20,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(10),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new Thickness(0, -10, -10, 0),
            Background = new SolidColorBrush(Color.FromArgb(220, 196, 43, 28)),
            BorderBrush = whiteBrush,
            BorderThickness = new Thickness(1),
            Opacity = 0.0
        };
        ToolTipService.SetToolTip(deleteBtn, "Delete shape");
        deleteBtn.Click += (_, _) => _viewModel.DeleteAnnotationWithUndo(shape);

        bool hovered = false;
        bool dragging = false;
        void UpdateChrome()
        {
            bool show = hovered || dragging || _selectedShapeId == shape.Id;
            selectionOutline.Opacity = show ? 1.0 : 0.0;
            resizeThumb.Opacity = show ? 1.0 : 0.0;
            resizeThumb.IsHitTestVisible = show;
            deleteBtn.Opacity = show ? 1.0 : 0.0;
            deleteBtn.IsHitTestVisible = show;
        }
        UpdateChrome();

        host.PointerEntered += (_, _) => { hovered = true; UpdateChrome(); };
        host.PointerExited += (_, _) => { hovered = false; UpdateChrome(); };

        double dragStartX = 0, dragStartY = 0;
        PdfPoint oldStart = shape.StartPoint;
        PdfPoint oldEnd = shape.EndPoint;
        host.PointerPressed += (_, e) =>
        {
            if (!_viewModel.CanAnnotate) return;
            dragging = true;
            _selectedShapeId = shape.Id;
            oldStart = shape.StartPoint;
            oldEnd = shape.EndPoint;
            _viewModel.HideSavedAnnotationLive(shape);
            shapeVisual.Opacity = 1.0;
            Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            host.CapturePointer(e.Pointer);
            UpdateChrome();
            e.Handled = true;
        };
        host.PointerMoved += (_, e) =>
        {
            if (!dragging) return;
            Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            double dx = pt.X - dragStartX;
            double dy = pt.Y - dragStartY;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            Canvas.SetLeft(host, Math.Clamp(Canvas.GetLeft(host) + dx, 0, Math.Max(0, _dipWidth - host.Width)));
            Canvas.SetTop(host, Math.Clamp(Canvas.GetTop(host) + dy, 0, Math.Max(0, _dipHeight - host.Height)));
            e.Handled = true;
        };
        host.PointerReleased += (_, e) =>
        {
            if (!dragging) return;
            dragging = false;
            host.ReleasePointerCapture(e.Pointer);
            double l = Canvas.GetLeft(host);
            double t = Canvas.GetTop(host);
            PdfRect newPdf = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + host.Width, t + host.Height), rot, _zoomScale);
            _viewModel.UpdateShapeWithUndo(
                shape,
                oldStart,
                oldEnd,
                new PdfPoint(newPdf.MinX, newPdf.MaxY),
                new PdfPoint(newPdf.MaxX, newPdf.MinY),
                notifyOnInitialExecute: false);
            UpdateChrome();
            e.Handled = true;
        };

        PdfPoint resizeOldStart = shape.StartPoint;
        PdfPoint resizeOldEnd = shape.EndPoint;
        resizeThumb.DragStarted += (_, _) =>
        {
            if (!_viewModel.CanAnnotate) return;
            dragging = true;
            _selectedShapeId = shape.Id;
            resizeOldStart = shape.StartPoint;
            resizeOldEnd = shape.EndPoint;
            _viewModel.HideSavedAnnotationLive(shape);
            shapeVisual.Opacity = 1.0;
            UpdateChrome();
        };
        resizeThumb.DragDelta += (_, e) =>
        {
            if (!_viewModel.CanAnnotate) return;
            double curL = Canvas.GetLeft(host);
            double curT = Canvas.GetTop(host);
            double newW = Math.Clamp(host.Width + e.HorizontalChange, 14, Math.Max(14, _dipWidth - curL));
            double newH = Math.Clamp(host.Height + e.VerticalChange, 14, Math.Max(14, _dipHeight - curT));
            bool shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            if (shift)
            {
                double side = Math.Min(Math.Max(newW, newH), Math.Min(_dipWidth - curL, _dipHeight - curT));
                newW = side;
                newH = side;
            }
            host.Width = newW;
            host.Height = newH;
        };
        resizeThumb.DragCompleted += (_, _) =>
        {
            dragging = false;
            double l = Canvas.GetLeft(host);
            double t = Canvas.GetTop(host);
            PdfRect newPdf = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + host.Width, t + host.Height), rot, _zoomScale);
            _viewModel.UpdateShapeWithUndo(
                shape,
                resizeOldStart,
                resizeOldEnd,
                new PdfPoint(newPdf.MinX, newPdf.MaxY),
                new PdfPoint(newPdf.MaxX, newPdf.MinY),
                notifyOnInitialExecute: false);
            UpdateChrome();
        };

        host.Children.Add(shapeVisual);
        host.Children.Add(selectionOutline);
        host.Children.Add(resizeThumb);
        host.Children.Add(deleteBtn);

        InteractiveWidgetsCanvas.Children.Add(host);
        _shapeInteractiveElements[shape.Id] = host;
    }

    private void AddImageControl(PdfPageInfo pageInfo, ImageAnnotationModel model)
    {
        if (_viewModel is null || model.PixelWidth <= 0 || model.PixelHeight <= 0 ||
            model.BgraPixels.Length < model.PixelWidth * model.PixelHeight * 4)
        {
            return;
        }

        int rot = _viewModel.UserRotationDeltaDegrees;
        PdfRect dip = pageInfo.PdfRectToDipRect(model.Bounds, rot, _zoomScale);
        double w = Math.Clamp(Math.Max(28, dip.Width), 24, Math.Max(28, _dipWidth - 4));
        double h = Math.Clamp(Math.Max(28, dip.Height), 24, Math.Max(28, _dipHeight - 4));
        double left = Math.Clamp(dip.MinX, 0, Math.Max(0, _dipWidth - w));
        double top = Math.Clamp(dip.MinY, 0, Math.Max(0, _dipHeight - h));

        var wb = new WriteableBitmap(model.PixelWidth, model.PixelHeight);
        using (Stream s = wb.PixelBuffer.AsStream())
        {
            s.Write(model.BgraPixels, 0, model.PixelWidth * model.PixelHeight * 4);
        }
        wb.Invalidate();

        bool showOverlayImage = model.IsNew || model.IsModified;
        var imgView = new Image
        {
            Source = wb,
            Stretch = Stretch.Fill,
            Opacity = showOverlayImage ? model.Opacity : 0.0,
            IsHitTestVisible = false
        };

        var accentBrush = new SolidColorBrush(Color.FromArgb(220, 0, 120, 212));
        var whiteBrush = new SolidColorBrush(Colors.White);

        var outline = new Border
        {
            BorderBrush = accentBrush,
            BorderThickness = new Thickness(1.5),
            CornerRadius = new CornerRadius(2),
            Opacity = 0.0,
            IsHitTestVisible = false
        };

        var resizeThumb = new Thumb
        {
            Width = 13,
            Height = 13,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(0, 0, -6, -6),
            Background = whiteBrush,
            BorderBrush = accentBrush,
            BorderThickness = new Thickness(2),
            CornerRadius = new CornerRadius(7),
            Opacity = 0.0
        };
        ToolTipService.SetToolTip(resizeThumb, "Drag to resize image (hold Shift for free ratio)");

        var deleteBtn = new Button
        {
            Content = new FontIcon { Glyph = "\uE711", FontSize = 9, Foreground = whiteBrush },
            Width = 22,
            Height = 22,
            MinWidth = 22,
            MinHeight = 22,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(11),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new Thickness(0, -10, -10, 0),
            Background = new SolidColorBrush(Color.FromArgb(225, 196, 43, 28)),
            BorderBrush = whiteBrush,
            BorderThickness = new Thickness(1),
            Opacity = 0.0
        };
        ToolTipService.SetToolTip(deleteBtn, "Delete image");
        deleteBtn.Click += (_, _) => _viewModel.DeleteAnnotationWithUndo(model);

        var container = new Grid
        {
            Width = w,
            Height = h,
            Background = new SolidColorBrush(Color.FromArgb(1, 0, 0, 0))
        };
        Canvas.SetLeft(container, left);
        Canvas.SetTop(container, top);
        ToolTipService.SetToolTip(container, "Drag to move image");

        bool isHovered = false;
        bool isDragging = false;
        void UpdateChrome()
        {
            bool show = isHovered || isDragging;
            outline.Opacity = show ? 1.0 : 0.0;
            resizeThumb.Opacity = show ? 1.0 : 0.0;
            resizeThumb.IsHitTestVisible = show;
            deleteBtn.Opacity = show ? 1.0 : 0.0;
            deleteBtn.IsHitTestVisible = show;
        }
        UpdateChrome();

        container.PointerEntered += (_, _) => { isHovered = true; UpdateChrome(); };
        container.PointerExited += (_, _) => { isHovered = false; UpdateChrome(); };

        double dragStartX = 0, dragStartY = 0;
        PdfRect boundsBeforeDrag = model.Bounds;
        container.PointerPressed += (_, e) =>
        {
            if (!_viewModel.CanAnnotate) return;
            isDragging = true;
            boundsBeforeDrag = model.Bounds;
            _viewModel.HideSavedAnnotationLive(model);
            imgView.Opacity = model.Opacity;
            Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            container.CapturePointer(e.Pointer);
            UpdateChrome();
            e.Handled = true;
        };
        container.PointerMoved += (_, e) =>
        {
            if (!isDragging) return;
            Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            double dx = pt.X - dragStartX;
            double dy = pt.Y - dragStartY;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            Canvas.SetLeft(container, Math.Clamp(Canvas.GetLeft(container) + dx, 0, Math.Max(0, _dipWidth - container.Width)));
            Canvas.SetTop(container, Math.Clamp(Canvas.GetTop(container) + dy, 0, Math.Max(0, _dipHeight - container.Height)));
            e.Handled = true;
        };
        container.PointerReleased += (_, e) =>
        {
            if (!isDragging) return;
            isDragging = false;
            container.ReleasePointerCapture(e.Pointer);
            double l = Canvas.GetLeft(container);
            double t = Canvas.GetTop(container);
            PdfRect newPdf = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + container.Width, t + container.Height), rot, _zoomScale);
            _viewModel.UpdateImageWithUndo(model, boundsBeforeDrag, newPdf, notifyOnInitialExecute: false);
            UpdateChrome();
            e.Handled = true;
        };

        PdfRect boundsBeforeResize = model.Bounds;
        double naturalAspect = model.PixelHeight / (double)model.PixelWidth;
        resizeThumb.DragStarted += (_, _) =>
        {
            if (!_viewModel.CanAnnotate) return;
            isDragging = true;
            boundsBeforeResize = model.Bounds;
            _viewModel.HideSavedAnnotationLive(model);
            imgView.Opacity = model.Opacity;
            UpdateChrome();
        };
        resizeThumb.DragDelta += (_, e) =>
        {
            if (!_viewModel.CanAnnotate) return;
            double curL = Canvas.GetLeft(container);
            double curT = Canvas.GetTop(container);
            bool freeRatio = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            double newW = Math.Clamp(container.Width + e.HorizontalChange, 28, Math.Max(28, _dipWidth - curL));
            double newH;
            if (freeRatio)
            {
                newH = Math.Clamp(container.Height + e.VerticalChange, 28, Math.Max(28, _dipHeight - curT));
            }
            else
            {
                newH = newW * naturalAspect;
                if (newH > _dipHeight - curT)
                {
                    newH = Math.Max(28, _dipHeight - curT);
                    newW = Math.Max(28, newH / naturalAspect);
                }
            }
            container.Width = newW;
            container.Height = newH;
        };
        resizeThumb.DragCompleted += (_, _) =>
        {
            isDragging = false;
            double l = Canvas.GetLeft(container);
            double t = Canvas.GetTop(container);
            PdfRect newPdf = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + container.Width, t + container.Height), rot, _zoomScale);
            _viewModel.UpdateImageWithUndo(model, boundsBeforeResize, newPdf, notifyOnInitialExecute: false);
            UpdateChrome();
        };

        container.Children.Add(imgView);
        container.Children.Add(outline);
        container.Children.Add(resizeThumb);
        container.Children.Add(deleteBtn);

        InteractiveWidgetsCanvas.Children.Add(container);
        _nonShapeInteractiveElements.Add(container);
    }

    private void AddFreeTextControl(PdfPageInfo pageInfo, FreeTextAnnotationModel model)
    {
        if (_viewModel is null)
        {
            return;
        }

        int rot = _viewModel.UserRotationDeltaDegrees;
        bool inverted = _viewModel.DarkModePageInversion;
        PdfRect dipBounds = pageInfo.PdfRectToDipRect(model.Bounds, rot, _zoomScale);
        double minH = Math.Max(28.0, model.FontSize * _zoomScale * 1.55 + 10.0);
        double w = Math.Clamp(Math.Max(140, dipBounds.Width), 96, Math.Max(140, _dipWidth - 8));
        double h = Math.Clamp(Math.Max(minH, dipBounds.Height), minH, Math.Max(minH, _dipHeight - 8));
        double left = Math.Clamp(dipBounds.MinX, 0, Math.Max(0, _dipWidth - w));
        double top = Math.Clamp(dipBounds.MinY, 0, Math.Max(0, _dipHeight - h));

        var editBgBrush = new SolidColorBrush(inverted
            ? Color.FromArgb(190, 32, 32, 36)
            : Color.FromArgb(195, 255, 255, 255));
        var activeBorderBrush = new SolidColorBrush(Color.FromArgb(155, 0, 120, 212));
        var transparentBrush = new SolidColorBrush(Colors.Transparent);
        var whiteBrush = new SolidColorBrush(Colors.White);

        // Borderless, ultra-clean text container directly over the PDF page
        var container = new Grid
        {
            Width = w,
            Height = h,
            RequestedTheme = inverted ? ElementTheme.Dark : ElementTheme.Light,
            Background = string.IsNullOrWhiteSpace(model.Text) ? editBgBrush : transparentBrush,
            BorderBrush = string.IsNullOrWhiteSpace(model.Text) ? activeBorderBrush : transparentBrush,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(4)
        };
        Canvas.SetLeft(container, left);
        Canvas.SetTop(container, top);

        bool nativeSavedUnmodified = model.NativeAnnotIndex >= 0 && !model.IsModified;

        var textBox = new TextBox
        {
            Text = model.Text,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = 26,
            Padding = new Thickness(4, 2, 10, 2),
            BorderThickness = new Thickness(0),
            PlaceholderText = "Type here...",
            IsReadOnly = !_viewModel.CanAnnotate,
            Opacity = nativeSavedUnmodified ? 0.0 : 1.0
        };
        ApplyFreeTextVisualStyle(textBox, model, inverted);
        AutomationProperties.SetName(textBox, "Added text annotation");

        // Sleek floating mini formatting pill positioned ABOVE the text box (zero clutter inside text!)
        var pillStack = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 3,
            VerticalAlignment = VerticalAlignment.Center
        };

        var dragHandle = new Border
        {
            Width = 22,
            Height = 22,
            CornerRadius = new CornerRadius(11),
            Background = transparentBrush,
            Child = new FontIcon
            {
                Glyph = "\uE76F",
                FontSize = 11,
                Opacity = 0.75,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            }
        };
        ToolTipService.SetToolTip(dragHandle, "Drag to move text");
        pillStack.Children.Add(dragHandle);

        var fontSizeLabel = new TextBlock
        {
            Text = $"{Math.Round(model.FontSize)}",
            FontSize = 11,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(2, 0, 2, 0),
            Opacity = 0.85
        };

        Button CreateMiniPillBtn(object content, string tooltip)
        {
            var btn = new Button
            {
                Content = content,
                MinWidth = 22,
                MinHeight = 22,
                Height = 22,
                Padding = new Thickness(4, 0, 4, 0),
                CornerRadius = new CornerRadius(11),
                Background = transparentBrush,
                BorderThickness = new Thickness(0),
                IsTabStop = false
            };
            ToolTipService.SetToolTip(btn, tooltip);
            return btn;
        }

        Button decFontBtn = CreateMiniPillBtn(new TextBlock { Text = "A-", FontSize = 11, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold }, "Decrease font size");
        Button incFontBtn = CreateMiniPillBtn(new TextBlock { Text = "A+", FontSize = 11, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold }, "Increase font size");

        void UpdateStyleInline(double? newSize, PdfAnnotationColor? newColor)
        {
            if (!_viewModel.CanAnnotate) return;
            _viewModel.HideSavedAnnotationLive(model);
            textBox.Opacity = 1.0;
            double sz = Math.Clamp(newSize ?? model.FontSize, 8.0, 48.0);
            PdfAnnotationColor col = newColor ?? model.TextColor;
            _viewModel.FreeTextFontSize = sz;
            _viewModel.FreeTextColor = col;
            _viewModel.UpdateFreeTextStyle(model, sz, col, model.LineSpacing);
            ApplyFreeTextVisualStyle(textBox, model, inverted);
            fontSizeLabel.Text = $"{Math.Round(model.FontSize)}";
        }

        decFontBtn.Click += (_, _) => UpdateStyleInline(model.FontSize - 2.0, null);
        incFontBtn.Click += (_, _) => UpdateStyleInline(model.FontSize + 2.0, null);

        pillStack.Children.Add(decFontBtn);
        pillStack.Children.Add(fontSizeLabel);
        pillStack.Children.Add(incFontBtn);
        pillStack.Children.Add(new Border
        {
            Width = 1,
            Height = 14,
            Margin = new Thickness(2, 0, 2, 0),
            Background = new SolidColorBrush(Color.FromArgb(60, 128, 128, 128))
        });

        var quickColors = new (string Name, PdfAnnotationColor Col)[]
        {
            ("Black", PdfAnnotationColor.InkBlack),
            ("Blue", PdfAnnotationColor.InkBlue),
            ("Red", PdfAnnotationColor.InkRed),
            ("Green", PdfAnnotationColor.InkGreen)
        };
        foreach ((string cName, PdfAnnotationColor cVal) in quickColors)
        {
            PdfAnnotationColor capturedColor = cVal;
            var dot = new Button
            {
                Width = 14,
                Height = 14,
                MinWidth = 14,
                MinHeight = 14,
                Padding = new Thickness(0),
                CornerRadius = new CornerRadius(7),
                Background = new SolidColorBrush(Color.FromArgb(255, cVal.R, cVal.G, cVal.B)),
                BorderBrush = new SolidColorBrush(Color.FromArgb(90, 160, 160, 160)),
                BorderThickness = new Thickness(1),
                IsTabStop = false
            };
            ToolTipService.SetToolTip(dot, $"{cName} text");
            dot.Click += (_, _) => UpdateStyleInline(null, capturedColor);
            pillStack.Children.Add(dot);
        }

        pillStack.Children.Add(new Border
        {
            Width = 1,
            Height = 14,
            Margin = new Thickness(2, 0, 2, 0),
            Background = new SolidColorBrush(Color.FromArgb(60, 128, 128, 128))
        });

        Button deleteBtn = CreateMiniPillBtn(
            new FontIcon { Glyph = "\uE74D", FontSize = 11, Foreground = new SolidColorBrush(Color.FromArgb(230, 196, 43, 28)) },
            "Delete text");
        deleteBtn.Click += (_, _) => _viewModel.DeleteAnnotationWithUndo(model);
        pillStack.Children.Add(deleteBtn);

        var floatingToolbar = new Border
        {
            Height = 28,
            Padding = new Thickness(5, 2, 5, 2),
            CornerRadius = new CornerRadius(14),
            RequestedTheme = inverted ? ElementTheme.Dark : ElementTheme.Light,
            Background = new SolidColorBrush(inverted ? Color.FromArgb(242, 42, 42, 46) : Color.FromArgb(245, 250, 250, 252)),
            BorderBrush = new SolidColorBrush(Color.FromArgb(70, 120, 120, 128)),
            BorderThickness = new Thickness(1),
            Child = pillStack,
            Opacity = 0.0,
            IsHitTestVisible = false
        };
        floatingToolbar.Shadow = new ThemeShadow();

        void PositionFloatingToolbar()
        {
            double boxLeft = Canvas.GetLeft(container);
            double boxTop = Canvas.GetTop(container);
            double tbTop = boxTop >= 36.0 ? boxTop - 32.0 : Math.Min(_dipHeight - 30.0, boxTop + container.Height + 4.0);
            double tbLeft = Math.Clamp(boxLeft, 2.0, Math.Max(2.0, _dipWidth - 235.0));
            Canvas.SetLeft(floatingToolbar, tbLeft);
            Canvas.SetTop(floatingToolbar, Math.Max(2.0, tbTop));
        }
        PositionFloatingToolbar();

        // Subtle circular bottom-right resize dot (only visible on focus/hover)
        var resizeThumb = new Thumb
        {
            Width = 10,
            Height = 10,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(0, 0, -4, -4),
            Background = whiteBrush,
            BorderBrush = activeBorderBrush,
            BorderThickness = new Thickness(1.5),
            CornerRadius = new CornerRadius(5)
        };
        ToolTipService.SetToolTip(resizeThumb, "Drag to resize text box");

        // Drag move via pill drag handle
        double dragStartX = 0, dragStartY = 0;
        bool dragging = false;
        PdfRect boundsBeforeDrag = model.Bounds;
        dragHandle.PointerPressed += (_, e) =>
        {
            if (!_viewModel.CanAnnotate) return;
            dragging = true;
            boundsBeforeDrag = model.Bounds;
            _viewModel.HideSavedAnnotationLive(model);
            textBox.Opacity = 1.0;
            Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            dragHandle.CapturePointer(e.Pointer);
            e.Handled = true;
        };
        dragHandle.PointerMoved += (_, e) =>
        {
            if (!dragging) return;
            Windows.Foundation.Point pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            double dx = pt.X - dragStartX;
            double dy = pt.Y - dragStartY;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            Canvas.SetLeft(container, Math.Clamp(Canvas.GetLeft(container) + dx, 0, Math.Max(0, _dipWidth - container.Width)));
            Canvas.SetTop(container, Math.Clamp(Canvas.GetTop(container) + dy, 0, Math.Max(0, _dipHeight - container.Height)));
            PositionFloatingToolbar();
            e.Handled = true;
        };
        dragHandle.PointerReleased += (_, e) =>
        {
            if (!dragging) return;
            dragging = false;
            dragHandle.ReleasePointerCapture(e.Pointer);
            double l = Canvas.GetLeft(container);
            double t = Canvas.GetTop(container);
            PdfRect newPdfBounds = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + container.Width, t + container.Height), rot, _zoomScale);
            _viewModel.RecordFreeTextEditWithUndo(model, boundsBeforeDrag, newPdfBounds, model.Text, model.Text, notifyOnInitialExecute: false);
            e.Handled = true;
        };

        PdfRect boundsBeforeResize = model.Bounds;
        resizeThumb.DragStarted += (_, _) =>
        {
            boundsBeforeResize = model.Bounds;
            _viewModel.HideSavedAnnotationLive(model);
            textBox.Opacity = 1.0;
        };
        resizeThumb.DragDelta += (_, e) =>
        {
            double curLeft = Canvas.GetLeft(container);
            double curTop = Canvas.GetTop(container);
            container.Width = Math.Clamp(container.Width + e.HorizontalChange, 84, Math.Max(84, _dipWidth - curLeft));
            container.Height = Math.Clamp(container.Height + e.VerticalChange, 28, Math.Max(28, _dipHeight - curTop));
            PositionFloatingToolbar();
        };
        resizeThumb.DragCompleted += (_, _) =>
        {
            double l = Canvas.GetLeft(container);
            double t = Canvas.GetTop(container);
            PdfRect newPdfBounds = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + container.Width, t + container.Height), rot, _zoomScale);
            _viewModel.RecordFreeTextEditWithUndo(model, boundsBeforeResize, newPdfBounds, model.Text, model.Text, notifyOnInitialExecute: false);
        };

        bool isFocused = false;
        bool isBoxHovered = false;
        bool isToolbarHovered = false;
        void UpdateChromeVisibility()
        {
            bool showChrome = isFocused || isBoxHovered || isToolbarHovered || dragging || string.IsNullOrWhiteSpace(textBox.Text);
            floatingToolbar.Opacity = showChrome ? 1.0 : 0.0;
            floatingToolbar.IsHitTestVisible = showChrome;
            resizeThumb.Opacity = showChrome ? 1.0 : 0.0;
            resizeThumb.IsHitTestVisible = showChrome;
            container.BorderBrush = showChrome ? activeBorderBrush : transparentBrush;
            container.Background = showChrome ? editBgBrush : transparentBrush;
            PositionFloatingToolbar();
        }

        UpdateChromeVisibility();
        container.PointerEntered += (_, _) => { isBoxHovered = true; UpdateChromeVisibility(); };
        container.PointerExited += (_, _) => { isBoxHovered = false; UpdateChromeVisibility(); };
        floatingToolbar.PointerEntered += (_, _) => { isToolbarHovered = true; UpdateChromeVisibility(); };
        floatingToolbar.PointerExited += (_, _) => { isToolbarHovered = false; UpdateChromeVisibility(); };

        string committedText = model.Text;
        textBox.GotFocus += (_, _) =>
        {
            isFocused = true;
            _activeFreeTextModel = model;
            _viewModel.HideSavedAnnotationLive(model);
            textBox.Opacity = 1.0;
            UpdateChromeVisibility();
        };
        textBox.TextChanged += (_, _) =>
        {
            model.Text = textBox.Text;
            model.IsModified = true;
            _viewModel.MarkUnsavedWithoutRedraw();

            // Smoothly auto-grow box height as user types multiple lines
            int lineBreaks = Math.Max(1, textBox.Text.Split('\n').Length);
            double approxCharsPerLine = Math.Max(8.0, (container.Width - 16.0) / Math.Max(5.5, textBox.FontSize * 0.56));
            int wrappedLines = 0;
            foreach (string seg in textBox.Text.Split('\n'))
            {
                wrappedLines += Math.Max(1, (int)Math.Ceiling(Math.Max(1, seg.Length) / approxCharsPerLine));
            }
            int effectiveLines = Math.Max(lineBreaks, wrappedLines);
            double desiredH = effectiveLines * (textBox.FontSize * 1.42) + 14.0;
            double curTop = Canvas.GetTop(container);
            if (desiredH > container.Height && curTop + desiredH < _dipHeight - 4.0)
            {
                container.Height = Math.Clamp(desiredH, container.Height, Math.Max(container.Height, _dipHeight - curTop - 4.0));
                double curLeft = Canvas.GetLeft(container);
                model.Bounds = pageInfo.DipRectToPdfRect(
                    new PdfRect(curLeft, curTop, curLeft + container.Width, curTop + container.Height),
                    rot,
                    _zoomScale);
            }
            UpdateChromeVisibility();
        };
        textBox.LostFocus += (_, _) =>
        {
            isFocused = false;
            if (_activeFreeTextModel == model)
            {
                _activeFreeTextModel = null;
            }
            UpdateChromeVisibility();
            if (textBox.Text != committedText)
            {
                string old = committedText;
                committedText = textBox.Text;
                _viewModel.RecordFreeTextEditWithUndo(model, model.Bounds, model.Bounds, old, textBox.Text, notifyOnInitialExecute: false);
            }
        };
        textBox.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Escape)
            {
                Focus(FocusState.Programmatic);
                e.Handled = true;
            }
        };

        container.Children.Add(textBox);
        container.Children.Add(resizeThumb);

        InteractiveWidgetsCanvas.Children.Add(container);
        InteractiveWidgetsCanvas.Children.Add(floatingToolbar);
        _nonShapeInteractiveElements.Add(container);
        _nonShapeInteractiveElements.Add(floatingToolbar);
        _freeTextControls[model.Id] = (container, textBox, floatingToolbar, resizeThumb, model, inverted);

        if (_pendingFocusFreeTextId == model.Id)
        {
            _pendingFocusFreeTextId = null;
            textBox.Loaded += (_, _) =>
            {
                DispatcherQueue.TryEnqueue(() =>
                {
                    textBox.Focus(FocusState.Programmatic);
                    textBox.SelectionStart = textBox.Text.Length;
                });
            };
        }
    }

    private void ApplyFreeTextVisualStyle(TextBox textBox, FreeTextAnnotationModel model, bool inverted)
    {
        double luma = 0.299 * model.TextColor.R + 0.587 * model.TextColor.G + 0.114 * model.TextColor.B;
        Color displayColor = inverted && luma < 90
            ? Color.FromArgb(255, 234, 234, 234)
            : Color.FromArgb(255, model.TextColor.R, model.TextColor.G, model.TextColor.B);

        var fgBrush = new SolidColorBrush(displayColor);
        var placeholderBrush = new SolidColorBrush(inverted
            ? Color.FromArgb(140, 210, 210, 210)
            : Color.FromArgb(140, 90, 90, 90));
        var transparentBrush = new SolidColorBrush(Colors.Transparent);

        double fontDip = Math.Max(9.0, model.FontSize * _zoomScale);
        double extraPadY = Math.Max(0.0, (Math.Clamp(model.LineSpacing, 1.0, 2.5) - 1.0) * 5.0);
        textBox.FontSize = fontDip;
        textBox.Padding = new Thickness(4, 2 + extraPadY, 10, 2 + extraPadY);
        textBox.Foreground = fgBrush;
        textBox.Background = transparentBrush;

        textBox.Resources["TextControlForeground"] = fgBrush;
        textBox.Resources["TextControlForegroundPointerOver"] = fgBrush;
        textBox.Resources["TextControlForegroundFocused"] = fgBrush;
        textBox.Resources["TextControlPlaceholderForeground"] = placeholderBrush;
        textBox.Resources["TextControlPlaceholderForegroundPointerOver"] = placeholderBrush;
        textBox.Resources["TextControlPlaceholderForegroundFocused"] = placeholderBrush;
        textBox.Resources["TextControlBackground"] = transparentBrush;
        textBox.Resources["TextControlBackgroundPointerOver"] = transparentBrush;
        textBox.Resources["TextControlBackgroundFocused"] = transparentBrush;
        textBox.Resources["TextControlBorderBrush"] = transparentBrush;
        textBox.Resources["TextControlBorderBrushPointerOver"] = transparentBrush;
        textBox.Resources["TextControlBorderBrushFocused"] = transparentBrush;
        textBox.Resources["TextControlBorderThemeThicknessFocused"] = new Thickness(0);
    }

    private void AddStickyNotePin(
        PdfPageInfo pageInfo,
        double pdfX,
        double pdfY,
        PdfAnnotationColor color,
        string initialText,
        Action<string> onSave,
        Action onDelete,
        bool openInitially = false,
        Action? onCloseInitial = null)
    {
        if (_viewModel is null)
        {
            return;
        }

        PdfPoint dipPt = pageInfo.PdfToDip(pdfX, pdfY, _viewModel.UserRotationDeltaDegrees, _zoomScale);
        var pinButton = new Button
        {
            Width = 26,
            Height = 26,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(13),
            Background = new SolidColorBrush(Color.FromArgb(245, color.R, color.G, color.B)),
            BorderBrush = new SolidColorBrush(Color.FromArgb(180, 60, 60, 60)),
            BorderThickness = new Thickness(1),
            Content = new FontIcon { Glyph = "\uE90A", FontSize = 13, Foreground = new SolidColorBrush(Colors.Black) }
        };
        AutomationProperties.SetName(pinButton, $"Comment note: {initialText}");
        ToolTipService.SetToolTip(pinButton, string.IsNullOrWhiteSpace(initialText) ? "Open comment" : initialText);

        Canvas.SetLeft(pinButton, Math.Clamp(dipPt.X - 13, 0, Math.Max(0, _dipWidth - 26)));
        Canvas.SetTop(pinButton, Math.Clamp(dipPt.Y - 13, 0, Math.Max(0, _dipHeight - 26)));

        var noteBox = new TextBox
        {
            Text = initialText,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinWidth = 240,
            MinHeight = 84,
            PlaceholderText = "Add a comment...",
            IsReadOnly = !_viewModel.CanAnnotate
        };

        var saveBtn = new Button { Content = "Save", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var delBtn = new Button { Content = "Delete", IsEnabled = _viewModel.CanAnnotate };

        var btnRow = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 8,
            HorizontalAlignment = HorizontalAlignment.Right
        };
        btnRow.Children.Add(delBtn);
        btnRow.Children.Add(saveBtn);

        var flyoutPanel = new StackPanel { Spacing = 10, Width = 260 };
        flyoutPanel.Children.Add(new TextBlock { Text = "Comment", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        flyoutPanel.Children.Add(noteBox);
        flyoutPanel.Children.Add(btnRow);

        var flyout = new Flyout
        {
            Content = flyoutPanel,
            ShouldConstrainToRootBounds = false,
            FlyoutPresenterStyle = (Style)Application.Current.Resources["AcrylicFlyoutPresenterStyle"],
            SystemBackdrop = new DesktopAcrylicBackdrop()
        };

        saveBtn.Click += (_, _) =>
        {
            onSave(noteBox.Text);
            flyout.Hide();
        };
        delBtn.Click += (_, _) =>
        {
            flyout.Hide();
            onDelete();
        };
        flyout.Closed += (_, _) => onCloseInitial?.Invoke();

        pinButton.Flyout = flyout;
        InteractiveWidgetsCanvas.Children.Add(pinButton);
        _nonShapeInteractiveElements.Add(pinButton);

        if (openInitially)
        {
            pinButton.Loaded += (_, _) => flyout.ShowAt(pinButton);
        }
    }

    private void AddFormFieldControl(PdfPageInfo pageInfo, PdfFormFieldModel field)
    {
        if (_viewModel is null)
        {
            return;
        }

        PdfRect dipBounds = pageInfo.PdfRectToDipRect(field.Bounds, _viewModel.UserRotationDeltaDegrees, _zoomScale);
        double w = Math.Max(16, dipBounds.Width);
        double h = Math.Max(16, dipBounds.Height);
        bool editable = !field.IsReadOnly && _viewModel.CanFillForms;

        FrameworkElement? control = null;

        switch (field.FieldType)
        {
            case PdfFormFieldType.TextField:
            {
                if (field.IsPassword)
                {
                    var pb = new PasswordBox
                    {
                        Width = w,
                        Height = h,
                        Password = field.Value,
                        IsEnabled = editable,
                        FontSize = Math.Clamp(h * 0.55, 10, 18),
                        Padding = new Thickness(4, 1, 4, 1),
                        Background = new SolidColorBrush(Color.FromArgb(220, 238, 244, 255))
                    };
                    string prev = field.Value;
                    pb.LostFocus += (_, _) =>
                    {
                        if (pb.Password != prev)
                        {
                            _viewModel.RecordFormFieldEdit(field, prev, field.IsChecked, field.SelectedOptionIndex, pb.Password, field.IsChecked, field.SelectedOptionIndex);
                            prev = pb.Password;
                        }
                    };
                    control = pb;
                }
                else
                {
                    var tb = new TextBox
                    {
                        Width = w,
                        Height = h,
                        Text = field.Value,
                        AcceptsReturn = field.IsMultiline,
                        TextWrapping = field.IsMultiline ? TextWrapping.Wrap : TextWrapping.NoWrap,
                        IsReadOnly = !editable,
                        FontSize = Math.Clamp(field.IsMultiline ? 12 * _zoomScale : h * 0.55, 9, 18),
                        Padding = new Thickness(4, 1, 4, 1),
                        Background = new SolidColorBrush(Color.FromArgb(210, 238, 244, 255)),
                        Foreground = new SolidColorBrush(Colors.Black)
                    };
                    string prev = field.Value;
                    tb.LostFocus += (_, _) =>
                    {
                        if (tb.Text != prev)
                        {
                            _viewModel.RecordFormFieldEdit(field, prev, field.IsChecked, field.SelectedOptionIndex, tb.Text, field.IsChecked, field.SelectedOptionIndex);
                            prev = tb.Text;
                        }
                    };
                    control = tb;
                }
                break;
            }

            case PdfFormFieldType.CheckBox:
            {
                var cb = new CheckBox
                {
                    MinWidth = 0,
                    MinHeight = 0,
                    Width = Math.Max(20, w),
                    Height = Math.Max(20, h),
                    IsChecked = field.IsChecked,
                    IsEnabled = editable,
                    Padding = new Thickness(0)
                };
                cb.Click += (_, _) =>
                {
                    bool newVal = cb.IsChecked == true;
                    _viewModel.RecordFormFieldEdit(field, field.Value, field.IsChecked, field.SelectedOptionIndex, newVal ? field.ExportValue : "Off", newVal, field.SelectedOptionIndex);
                };
                control = cb;
                break;
            }

            case PdfFormFieldType.RadioButton:
            {
                var rb = new RadioButton
                {
                    MinWidth = 0,
                    MinHeight = 0,
                    Width = Math.Max(20, w),
                    Height = Math.Max(20, h),
                    GroupName = $"pdf_radio_{_pageIndex}_{field.Name}",
                    IsChecked = field.IsChecked,
                    IsEnabled = editable,
                    Padding = new Thickness(0)
                };
                rb.Click += (_, _) =>
                {
                    bool newVal = rb.IsChecked == true;
                    _viewModel.RecordFormFieldEdit(field, field.Value, field.IsChecked, field.SelectedOptionIndex, newVal ? field.ExportValue : "Off", newVal, field.SelectedOptionIndex);
                };
                control = rb;
                break;
            }

            case PdfFormFieldType.ComboBox:
            {
                var combo = new ComboBox
                {
                    Width = w,
                    Height = Math.Max(24, h),
                    ItemsSource = field.Options,
                    SelectedIndex = field.SelectedOptionIndex,
                    IsEnabled = editable,
                    FontSize = Math.Clamp(h * 0.5, 10, 16)
                };
                combo.SelectionChanged += (_, _) =>
                {
                    if (combo.SelectedIndex != field.SelectedOptionIndex && combo.SelectedIndex >= 0)
                    {
                        string val = field.Options[combo.SelectedIndex];
                        _viewModel.RecordFormFieldEdit(field, field.Value, field.IsChecked, field.SelectedOptionIndex, val, field.IsChecked, combo.SelectedIndex);
                    }
                };
                control = combo;
                break;
            }

            case PdfFormFieldType.ListBox:
            {
                var lb = new ListBox
                {
                    Width = w,
                    Height = h,
                    ItemsSource = field.Options,
                    SelectedIndex = field.SelectedOptionIndex,
                    IsEnabled = editable
                };
                lb.SelectionChanged += (_, _) =>
                {
                    if (lb.SelectedIndex != field.SelectedOptionIndex && lb.SelectedIndex >= 0)
                    {
                        string val = field.Options[lb.SelectedIndex];
                        _viewModel.RecordFormFieldEdit(field, field.Value, field.IsChecked, field.SelectedOptionIndex, val, field.IsChecked, lb.SelectedIndex);
                    }
                };
                control = lb;
                break;
            }

            case PdfFormFieldType.Signature:
            {
                var sigBtn = new Button
                {
                    Width = w,
                    Height = h,
                    Background = new SolidColorBrush(Color.FromArgb(30, 0, 120, 212)),
                    BorderBrush = new SolidColorBrush(Color.FromArgb(140, 0, 120, 212)),
                    BorderThickness = new Thickness(1),
                    Padding = new Thickness(2)
                };
                ToolTipService.SetToolTip(sigBtn, "Inspect digital signature");
                sigBtn.Click += (_, _) => _viewModel.ShowSignaturesCommand.Execute(null);
                control = sigBtn;
                break;
            }
        }

        if (control is not null)
        {
            control.TabIndex = field.TabOrder;
            AutomationProperties.SetName(control, field.AccessibleLabel);
            Canvas.SetLeft(control, dipBounds.MinX);
            Canvas.SetTop(control, dipBounds.MinY);
            InteractiveWidgetsCanvas.Children.Add(control);
            _nonShapeInteractiveElements.Add(control);
        }
    }

    private Rectangle AddCanvasRect(Canvas canvas, PdfPageInfo pageInfo, PdfRect pdfRect, Brush fill)
    {
        int rot = _viewModel?.UserRotationDeltaDegrees ?? 0;
        PdfRect dip = pageInfo.PdfRectToDipRect(pdfRect, rot, _zoomScale);
        var rect = new Rectangle
        {
            Width = Math.Max(2, dip.Width),
            Height = Math.Max(2, dip.Height),
            Fill = fill
        };
        Canvas.SetLeft(rect, dip.MinX);
        Canvas.SetTop(rect, dip.MinY);
        canvas.Children.Add(rect);
        return rect;
    }

    private async void OnOverlayPointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_viewModel?.Session is null || GetPageInfo() is not { } pageInfo)
        {
            return;
        }

        Focus(FocusState.Pointer);
        PointerPoint pp = e.GetCurrentPoint(PointerOverlay);
        if (!pp.Properties.IsLeftButtonPressed && pp.PointerDeviceType == PointerDeviceType.Mouse)
        {
            return;
        }

        _isPointerDown = true;
        _activePointerId = e.Pointer.PointerId;
        PointerOverlay.CapturePointer(e.Pointer);

        PdfPoint pdfPt = pageInfo.DipToPdf(pp.Position.X, pp.Position.Y, _viewModel.UserRotationDeltaDegrees, _zoomScale);

        // Windows Ink stylus inverted eraser tip acts as eraser regardless of selected tool
        bool actAsEraser = _viewModel.ActiveTool == PdfAnnotationTool.Erase ||
                           (pp.PointerDeviceType == PointerDeviceType.Pen && pp.Properties.IsEraser);

        if (actAsEraser)
        {
            _erasedDuringDrag.Clear();
            TryEraseAtPdfPoint(pdfPt);
            return;
        }

        bool actAsFreehandHighlight = _viewModel.ActiveTool == PdfAnnotationTool.Highlight && _viewModel.IsFreehandHighlighter;
        bool actAsDraw = _viewModel.ActiveTool == PdfAnnotationTool.Draw ||
                         actAsFreehandHighlight ||
                         (pp.PointerDeviceType == PointerDeviceType.Pen && _viewModel.ActiveTool == PdfAnnotationTool.Cursor);

        if (actAsDraw)
        {
            if (!_viewModel.CanAnnotate)
            {
                return;
            }

            _isDrawingFreehandHighlight = actAsFreehandHighlight;
            _liveInkPoints.Clear();
            float pressure = pp.PointerDeviceType == PointerDeviceType.Pen ? pp.Properties.Pressure : 0.5f;
            _liveInkPoints.Add(new InkStrokePoint(pdfPt.X, pdfPt.Y, pressure));

            PdfAnnotationColor drawColor = actAsFreehandHighlight ? _viewModel.HighlightColor : _viewModel.InkColor;
            double drawOpacity = actAsFreehandHighlight ? _viewModel.HighlightOpacity : _viewModel.InkOpacity;
            byte drawAlpha = (byte)Math.Clamp(Math.Round(drawOpacity * 255.0), 30, 255);
            double drawWidth = actAsFreehandHighlight
                ? _viewModel.FreehandHighlighterWidth
                : _viewModel.InkStrokeWidth * (0.6 + pressure * 0.8);

            _liveInkPolyline = new Polyline
            {
                Stroke = new SolidColorBrush(Color.FromArgb(drawAlpha, drawColor.R, drawColor.G, drawColor.B)),
                StrokeThickness = Math.Max(1.0, drawWidth * _zoomScale),
                StrokeLineJoin = PenLineJoin.Round,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round
            };
            _liveInkPolyline.Points.Add(pp.Position);
            AnnotationInkCanvas.Children.Add(_liveInkPolyline);
            return;
        }

        if (_viewModel.IsShapeToolActive)
        {
            if (!_viewModel.CanAnnotate)
            {
                return;
            }

            if (_selectedShapeId is not null)
            {
                _selectedShapeId = null;
                RedrawAnnotationsAndWidgets();
            }

            _isDrawingShape = true;
            _shapeStartPdfPt = pdfPt;
            _shapeEndPdfPt = pdfPt;
            ClearLiveShapePreview();
            return;
        }

        if (_viewModel.ActiveTool == PdfAnnotationTool.AddText)
        {
            _isPointerDown = false;
            PointerOverlay.ReleasePointerCapture(e.Pointer);
            e.Handled = true;
            if (_viewModel.CanAnnotate)
            {
                PlaceFreeTextAtDipPosition(pageInfo, pp.Position.X, pp.Position.Y, string.Empty, autoFocus: true);
                _viewModel.ActiveTool = PdfAnnotationTool.Cursor;
            }
            return;
        }

        if (_viewModel.ActiveTool == PdfAnnotationTool.AddNote)
        {
            _isPointerDown = false;
            PointerOverlay.ReleasePointerCapture(e.Pointer);
            e.Handled = true;
            if (_viewModel.CanAnnotate)
            {
                var note = new StickyNoteAnnotationModel
                {
                    PageIndex = _pageIndex,
                    X = pdfPt.X,
                    Y = pdfPt.Y,
                    Text = string.Empty,
                    Color = _viewModel.HighlightColor,
                    IsOpen = true
                };
                _viewModel.ActiveTool = PdfAnnotationTool.Cursor;
                _viewModel.AddAnnotationWithUndo(note);
            }
            return;
        }

        // Cursor or Highlight mode: start synchronous drag selection / highlight tracking
        if (_selectedShapeId is not null)
        {
            _selectedShapeId = null;
            RedrawAnnotationsAndWidgets();
        }
        _dragStartPdfPt = pdfPt;
        _dragCurrentPdfPt = pdfPt;
        _selectionRects = Array.Empty<PdfRect>();
        _selectedText = string.Empty;

        if (_cachedTextLayout is null)
        {
            PageTextLayout? loadedLayout = await EnsureTextLayoutLoadedAsync();
            if (loadedLayout is not null)
            {
                _selectionAnchorChar = FindCharIndexForPoint(loadedLayout, _dragStartPdfPt);
            }
        }
        else
        {
            _selectionAnchorChar = FindCharIndexForPoint(_cachedTextLayout, _dragStartPdfPt);
        }

        _selectionEndChar = _selectionAnchorChar;

        if (_viewModel.IsCaretBrowsingEnabled &&
            _cachedTextLayout is not null &&
            _selectionAnchorChar >= 0 &&
            _selectionAnchorChar < _cachedTextLayout.Characters.Count)
        {
            _viewModel.ActiveCaret = new CaretPosition(
                _pageIndex,
                _selectionAnchorChar,
                _cachedTextLayout.Characters[_selectionAnchorChar].Bounds);
        }

        RedrawSelectionAndCaret();
    }

    private void OnOverlayPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (!_isPointerDown || e.Pointer.PointerId != _activePointerId || _viewModel?.Session is null || GetPageInfo() is not { } pageInfo)
        {
            return;
        }

        PointerPoint pp = e.GetCurrentPoint(PointerOverlay);
        PdfPoint pdfPt = pageInfo.DipToPdf(pp.Position.X, pp.Position.Y, _viewModel.UserRotationDeltaDegrees, _zoomScale);

        if (_viewModel.ActiveTool == PdfAnnotationTool.Erase ||
            (pp.PointerDeviceType == PointerDeviceType.Pen && pp.Properties.IsEraser))
        {
            TryEraseAtPdfPoint(pdfPt);
            return;
        }

        if (_liveInkPolyline is not null)
        {
            float pressure = pp.PointerDeviceType == PointerDeviceType.Pen ? pp.Properties.Pressure : 0.5f;
            _liveInkPoints.Add(new InkStrokePoint(pdfPt.X, pdfPt.Y, pressure));
            _liveInkPolyline.Points.Add(pp.Position);
            return;
        }

        if (_isDrawingShape)
        {
            bool shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            PdfShapeKind kind = GetActiveShapeKind();
            _shapeEndPdfPt = ConstrainShapeEndPoint(_shapeStartPdfPt, pdfPt, kind, shift);
            ClearLiveShapePreview();
            ShapeAnnotationModel preview = BuildCurrentShapeModel(kind, _shapeStartPdfPt, _shapeEndPdfPt);
            _liveShapeElements.AddRange(RenderShapeToCanvas(AnnotationInkCanvas, pageInfo, preview));
            return;
        }

        _dragCurrentPdfPt = pdfPt;
        UpdateDragSelectionGeometry(pageInfo);
        RedrawSelectionAndCaret();
    }

    private async void OnOverlayPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (!_isPointerDown || e.Pointer.PointerId != _activePointerId)
        {
            return;
        }

        _isPointerDown = false;
        PointerOverlay.ReleasePointerCapture(e.Pointer);

        if (_viewModel?.Session is null || GetPageInfo() is not { } pageInfo)
        {
            return;
        }

        if (_liveInkPolyline is not null)
        {
            AnnotationInkCanvas.Children.Remove(_liveInkPolyline);
            _liveInkPolyline = null;
            bool wasFreehandHl = _isDrawingFreehandHighlight;
            _isDrawingFreehandHighlight = false;

            if (_liveInkPoints.Count > 0)
            {
                PdfAnnotationColor baseCol = wasFreehandHl ? _viewModel.HighlightColor : _viewModel.InkColor;
                double op = wasFreehandHl ? _viewModel.HighlightOpacity : _viewModel.InkOpacity;
                byte alpha = (byte)Math.Clamp(Math.Round(op * 255.0), 30, 255);
                var ink = new InkAnnotationModel
                {
                    PageIndex = _pageIndex,
                    Strokes = { new List<InkStrokePoint>(_liveInkPoints) },
                    Color = new PdfAnnotationColor(alpha, baseCol.R, baseCol.G, baseCol.B),
                    StrokeWidth = wasFreehandHl ? _viewModel.FreehandHighlighterWidth : _viewModel.InkStrokeWidth
                };
                _liveInkPoints.Clear();
                _viewModel.AddAnnotationWithUndo(ink);
            }
            return;
        }

        if (_isDrawingShape)
        {
            _isDrawingShape = false;
            ClearLiveShapePreview();

            PointerPoint shpPp = e.GetCurrentPoint(PointerOverlay);
            PdfPoint endPdf = pageInfo.DipToPdf(shpPp.Position.X, shpPp.Position.Y, _viewModel.UserRotationDeltaDegrees, _zoomScale);
            bool shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            PdfShapeKind kind = GetActiveShapeKind();
            _shapeEndPdfPt = ConstrainShapeEndPoint(_shapeStartPdfPt, endPdf, kind, shift);

            if (double.Hypot(_shapeEndPdfPt.X - _shapeStartPdfPt.X, _shapeEndPdfPt.Y - _shapeStartPdfPt.Y) >= 5.0)
            {
                ShapeAnnotationModel shape = BuildCurrentShapeModel(kind, _shapeStartPdfPt, _shapeEndPdfPt);
                _selectedShapeId = shape.Id;
                _viewModel.AddAnnotationWithUndo(shape);
            }
            return;
        }

        PointerPoint pp = e.GetCurrentPoint(PointerOverlay);
        PdfPoint pdfPt = pageInfo.DipToPdf(pp.Position.X, pp.Position.Y, _viewModel.UserRotationDeltaDegrees, _zoomScale);
        _dragCurrentPdfPt = pdfPt;

        if (_cachedTextLayout is null && _textLayoutTask is not null)
        {
            await EnsureTextLayoutLoadedAsync();
        }
        UpdateDragSelectionGeometry(pageInfo);

        if (_viewModel.ActiveTool == PdfAnnotationTool.Highlight)
        {
            if (_selectionRects.Count > 0 && _viewModel.CanAnnotate)
            {
                var hl = new HighlightAnnotationModel
                {
                    PageIndex = _pageIndex,
                    QuadRects = _selectionRects.ToList(),
                    Color = _viewModel.HighlightColor,
                    Opacity = _viewModel.HighlightOpacity
                };
                _selectionRects = Array.Empty<PdfRect>();
                _selectedText = string.Empty;
                RedrawSelectionAndCaret();
                _viewModel.AddAnnotationWithUndo(hl);
            }
            else
            {
                _selectionRects = Array.Empty<PdfRect>();
                _selectedText = string.Empty;
                RedrawSelectionAndCaret();
            }
            return;
        }

        RedrawSelectionAndCaret();

        // Single click in Cursor mode: activate hyperlink if present
        if (_viewModel.ActiveTool == PdfAnnotationTool.Cursor && _selectionRects.Count <= 1 && string.IsNullOrEmpty(_selectedText))
        {
            try
            {
                PdfLinkTarget? link = await _viewModel.Session.HitTestLinkAsync(_pageIndex, pdfPt.X, pdfPt.Y);
                if (link is not null)
                {
                    await ActivateLinkTargetAsync(link);
                }
            }
            catch (ObjectDisposedException)
            {
                // Ignore if document closed mid-click
            }
        }
    }

    private void UpdateDragSelectionGeometry(PdfPageInfo pageInfo)
    {
        if (_viewModel is null)
        {
            return;
        }

        double dragDistPdf = double.Hypot(_dragCurrentPdfPt.X - _dragStartPdfPt.X, _dragCurrentPdfPt.Y - _dragStartPdfPt.Y);
        if (_cachedTextLayout is { Characters.Count: > 0 })
        {
            (_selectedText, _selectionRects) = ResolveTextSelection(_cachedTextLayout, _dragStartPdfPt, _dragCurrentPdfPt, dragDistPdf);
        }
        else
        {
            _selectedText = string.Empty;
            _selectionRects = Array.Empty<PdfRect>();
        }

        // Fallback for Highlight mode over scanned/image pages or non-text diagrams
        if (_viewModel.ActiveTool == PdfAnnotationTool.Highlight &&
            _selectionRects.Count == 0 &&
            dragDistPdf >= 6.0)
        {
            _selectionRects = new[] { BuildFreeformHighlightRect(_dragStartPdfPt, _dragCurrentPdfPt, pageInfo) };
        }
    }

    private PdfRect BuildFreeformHighlightRect(PdfPoint startPdf, PdfPoint endPdf, PdfPageInfo pageInfo)
    {
        int rot = _viewModel?.UserRotationDeltaDegrees ?? 0;
        PdfPoint d1 = pageInfo.PdfToDip(startPdf.X, startPdf.Y, rot, _zoomScale);
        PdfPoint d2 = pageInfo.PdfToDip(endPdf.X, endPdf.Y, rot, _zoomScale);

        double minX = Math.Clamp(Math.Min(d1.X, d2.X), 2.0, Math.Max(2.0, _dipWidth - 2.0));
        double maxX = Math.Clamp(Math.Max(d1.X, d2.X), 2.0, Math.Max(2.0, _dipWidth - 2.0));
        double minY = Math.Clamp(Math.Min(d1.Y, d2.Y), 2.0, Math.Max(2.0, _dipHeight - 2.0));
        double maxY = Math.Clamp(Math.Max(d1.Y, d2.Y), 2.0, Math.Max(2.0, _dipHeight - 2.0));

        double minBandHeightDip = 16.0 * _zoomScale;
        if (maxY - minY < minBandHeightDip)
        {
            double midY = (minY + maxY) / 2.0;
            minY = Math.Clamp(midY - minBandHeightDip / 2.0, 2.0, Math.Max(2.0, _dipHeight - minBandHeightDip));
            maxY = Math.Clamp(minY + minBandHeightDip, 2.0, _dipHeight - 2.0);
        }

        double minBandWidthDip = 8.0 * _zoomScale;
        if (maxX - minX < minBandWidthDip)
        {
            maxX = Math.Clamp(minX + minBandWidthDip, 2.0, _dipWidth - 2.0);
        }

        return pageInfo.DipRectToPdfRect(new PdfRect(minX, minY, maxX, maxY), rot, _zoomScale);
    }

    private static int FindCharIndexForPoint(PageTextLayout layout, PdfPoint pt)
    {
        int bestExact = -1;
        double bestExactDist = double.MaxValue;
        int bestSameLine = -1;
        double bestSameLineDist = double.MaxValue;
        int bestAny = -1;
        double bestAnyDist = double.MaxValue;

        for (int i = 0; i < layout.Characters.Count; i++)
        {
            PdfRect b = layout.Characters[i].Bounds;
            if (b.Width <= 0 && b.Height <= 0)
            {
                continue;
            }

            double cx = (b.MinX + b.MaxX) / 2.0;
            double cy = (b.MinY + b.MaxY) / 2.0;
            double dist = double.Hypot(pt.X - cx, pt.Y - cy);

            if (b.Contains(pt.X, pt.Y, tolerance: 6.0) && dist < bestExactDist)
            {
                bestExact = i;
                bestExactDist = dist;
            }

            if (pt.Y >= b.MinY - 12.0 && pt.Y <= b.MaxY + 12.0)
            {
                double horizDist = pt.X < b.MinX ? b.MinX - pt.X : (pt.X > b.MaxX ? pt.X - b.MaxX : 0.0);
                double score = horizDist + Math.Abs(pt.Y - cy) * 0.5;
                if (horizDist <= 36.0 && score < bestSameLineDist)
                {
                    bestSameLine = i;
                    bestSameLineDist = score;
                }
            }

            if (dist <= 28.0 && dist < bestAnyDist)
            {
                bestAny = i;
                bestAnyDist = dist;
            }
        }

        return bestExact >= 0 ? bestExact : (bestSameLine >= 0 ? bestSameLine : bestAny);
    }

    private static (string Text, IReadOnlyList<PdfRect> Rects) ResolveTextSelection(
        PageTextLayout layout,
        PdfPoint startPdf,
        PdfPoint endPdf,
        double dragDistPdf)
    {
        if (layout.Characters.Count == 0 || dragDistPdf < 4.0)
        {
            return (string.Empty, Array.Empty<PdfRect>());
        }

        int startIdx = FindCharIndexForPoint(layout, startPdf);
        int endIdx = FindCharIndexForPoint(layout, endPdf);

        if (startIdx >= 0 && endIdx >= 0)
        {
            int lo = Math.Min(startIdx, endIdx);
            int hi = Math.Max(startIdx, endIdx);
            int len = hi - lo + 1;
            string text = layout.FullText.Substring(lo, Math.Min(len, layout.FullText.Length - lo));

            var charRects = new List<PdfRect>(len);
            for (int i = lo; i <= hi; i++)
            {
                PdfRect r = layout.Characters[i].Bounds;
                if (r.Width > 0 && r.Height > 0)
                {
                    charRects.Add(r);
                }
            }

            IReadOnlyList<PdfRect> merged = MergeLineRects(charRects);
            if (merged.Count > 0)
            {
                return (text, merged);
            }
        }

        // Box-intersection fallback if user started/ended drag in margins over multiple lines
        var dragBox = new PdfRect(
            Math.Min(startPdf.X, endPdf.X),
            Math.Max(startPdf.Y, endPdf.Y),
            Math.Max(startPdf.X, endPdf.X),
            Math.Min(startPdf.Y, endPdf.Y));

        var boxChars = new List<PageTextChar>();
        for (int i = 0; i < layout.Characters.Count; i++)
        {
            PageTextChar ch = layout.Characters[i];
            if (ch.Bounds.Width > 0 && ch.Bounds.Height > 0 && ch.Bounds.Intersects(dragBox))
            {
                boxChars.Add(ch);
            }
        }

        if (boxChars.Count > 0)
        {
            var sb = new System.Text.StringBuilder(boxChars.Count);
            var rects = new List<PdfRect>(boxChars.Count);
            foreach (PageTextChar ch in boxChars)
            {
                sb.Append(ch.Char);
                rects.Add(ch.Bounds);
            }
            return (sb.ToString(), MergeLineRects(rects));
        }

        return (string.Empty, Array.Empty<PdfRect>());
    }

    private static IReadOnlyList<PdfRect> MergeLineRects(List<PdfRect> charRects)
    {
        if (charRects.Count == 0)
        {
            return Array.Empty<PdfRect>();
        }

        var merged = new List<PdfRect>();
        PdfRect current = charRects[0].Normalized();

        for (int i = 1; i < charRects.Count; i++)
        {
            PdfRect next = charRects[i].Normalized();
            double curMidY = (current.MinY + current.MaxY) / 2.0;
            double nextMidY = (next.MinY + next.MaxY) / 2.0;
            double lineHeight = Math.Max(current.Height, next.Height);
            bool sameLine = Math.Abs(curMidY - nextMidY) <= Math.Max(6.0, lineHeight * 0.65);

            double horizontalGap = next.MinX >= current.MinX
                ? next.MinX - current.MaxX
                : current.MinX - next.MaxX;

            if (sameLine && horizontalGap <= Math.Max(36.0, lineHeight * 2.5))
            {
                current = new PdfRect(
                    Math.Min(current.MinX, next.MinX),
                    Math.Max(current.MaxY, next.MaxY),
                    Math.Max(current.MaxX, next.MaxX),
                    Math.Min(current.MinY, next.MinY));
            }
            else
            {
                merged.Add(current);
                current = next;
            }
        }

        merged.Add(current);
        return merged;
    }

    private void OnOverlayPointerCanceled(object sender, PointerRoutedEventArgs e)
    {
        _isPointerDown = false;
        _isDrawingFreehandHighlight = false;
        _isDrawingShape = false;
        ClearLiveShapePreview();
        if (_liveInkPolyline is not null)
        {
            AnnotationInkCanvas.Children.Remove(_liveInkPolyline);
            _liveInkPolyline = null;
        }
        _liveInkPoints.Clear();
    }

    private void ClearLiveShapePreview()
    {
        foreach (UIElement el in _liveShapeElements)
        {
            AnnotationInkCanvas.Children.Remove(el);
        }
        _liveShapeElements.Clear();
    }

    private PdfShapeKind GetActiveShapeKind() => (_viewModel?.ActiveTool) switch
    {
        PdfAnnotationTool.ShapeEllipse => PdfShapeKind.Ellipse,
        PdfAnnotationTool.ShapeArrow => PdfShapeKind.Arrow,
        _ => PdfShapeKind.Rectangle
    };

    private ShapeAnnotationModel BuildCurrentShapeModel(PdfShapeKind kind, PdfPoint startPdf, PdfPoint endPdf)
    {
        PdfAnnotationColor stroke = _viewModel?.ShapeStrokeColor ?? PdfAnnotationColor.InkRed;
        PdfAnnotationColor? fill = _viewModel?.ShapeUseFill == true && kind != PdfShapeKind.Arrow
            ? new PdfAnnotationColor(55, stroke.R, stroke.G, stroke.B)
            : null;
        return new ShapeAnnotationModel
        {
            PageIndex = _pageIndex,
            Kind = kind,
            StartPoint = startPdf,
            EndPoint = endPdf,
            StrokeColor = stroke,
            FillColor = fill,
            StrokeWidth = _viewModel?.ShapeStrokeWidth ?? 2.5,
            Opacity = _viewModel?.ShapeOpacity ?? 1.0
        };
    }

    private static PdfPoint ConstrainShapeEndPoint(PdfPoint start, PdfPoint end, PdfShapeKind kind, bool shift)
    {
        if (!shift)
        {
            return end;
        }

        double dx = end.X - start.X;
        double dy = end.Y - start.Y;
        if (kind == PdfShapeKind.Arrow)
        {
            double len = double.Hypot(dx, dy);
            double angle = Math.Atan2(dy, dx);
            double snapped = Math.Round(angle / (Math.PI / 4.0)) * (Math.PI / 4.0);
            return new PdfPoint(start.X + len * Math.Cos(snapped), start.Y + len * Math.Sin(snapped));
        }

        double side = Math.Max(Math.Abs(dx), Math.Abs(dy));
        return new PdfPoint(start.X + Math.Sign(dx == 0 ? 1 : dx) * side, start.Y + Math.Sign(dy == 0 ? 1 : dy) * side);
    }

    private void PlaceFreeTextAtDipPosition(PdfPageInfo pageInfo, double dipX, double dipY, string initialText, bool autoFocus)
    {
        if (_viewModel is null || !_viewModel.CanAnnotate)
        {
            return;
        }

        double boxW = Math.Clamp(210.0 * _zoomScale, 140.0, Math.Max(140.0, _dipWidth - 8.0));
        double boxH = Math.Clamp(Math.Max(34.0, _viewModel.FreeTextFontSize * _zoomScale * 1.65 + 10.0), 32.0, Math.Max(42.0, _dipHeight - 8.0));
        double left = Math.Clamp(dipX - 4.0, 4.0, Math.Max(4.0, _dipWidth - boxW - 4.0));
        double top = Math.Clamp(dipY - 12.0, 4.0, Math.Max(4.0, _dipHeight - boxH - 4.0));

        PdfRect pdfBounds = pageInfo.DipRectToPdfRect(
            new PdfRect(left, top, left + boxW, top + boxH),
            _viewModel.UserRotationDeltaDegrees,
            _zoomScale);

        var model = new FreeTextAnnotationModel
        {
            PageIndex = _pageIndex,
            Bounds = pdfBounds,
            Text = initialText,
            FontSize = _viewModel.FreeTextFontSize,
            TextColor = _viewModel.FreeTextColor,
            LineSpacing = _viewModel.FreeTextLineSpacing
        };
        if (autoFocus)
        {
            _pendingFocusFreeTextId = model.Id;
        }
        _viewModel.AddAnnotationWithUndo(model);
    }

    private void TryEraseAtPdfPoint(PdfPoint pdfPt)
    {
        if (_viewModel is null || !_viewModel.CanAnnotate)
        {
            return;
        }

        const double hitTolerance = 8.0;
        foreach (PdfAnnotationModel annot in _annotations.ToList())
        {
            if (annot.IsDeleted || _erasedDuringDrag.Contains(annot.Id))
            {
                continue;
            }

            bool hit = annot switch
            {
                HighlightAnnotationModel hl => hl.QuadRects.Any(q => q.Contains(pdfPt.X, pdfPt.Y, hitTolerance)),
                InkAnnotationModel ink => ink.Strokes.Any(s => s.Any(pt => double.Hypot(pt.X - pdfPt.X, pt.Y - pdfPt.Y) <= Math.Max(hitTolerance, ink.StrokeWidth + 4))),
                ShapeAnnotationModel shape => HitTestShape(shape, pdfPt, hitTolerance),
                _ => annot.GetBoundingBox().Contains(pdfPt.X, pdfPt.Y, hitTolerance)
            };

            if (hit)
            {
                _erasedDuringDrag.Add(annot.Id);
                _viewModel.DeleteAnnotationWithUndo(annot);
            }
        }
    }

    private static bool HitTestShape(ShapeAnnotationModel shape, PdfPoint pt, double tol)
    {
        double t = Math.Max(tol, shape.StrokeWidth + 4.0);
        if (shape.Kind == PdfShapeKind.Arrow)
        {
            return DistancePointToSegment(pt, shape.StartPoint, shape.EndPoint) <= t;
        }

        PdfRect b = shape.ShapeBounds;
        if (!b.Contains(pt.X, pt.Y, t))
        {
            return false;
        }
        if (shape.FillColor is { A: > 0 })
        {
            return true;
        }

        if (shape.Kind == PdfShapeKind.Ellipse)
        {
            double rx = Math.Max(1.0, b.Width / 2.0);
            double ry = Math.Max(1.0, b.Height / 2.0);
            double cx = (b.MinX + b.MaxX) / 2.0;
            double cy = (b.MinY + b.MaxY) / 2.0;
            double norm = Math.Sqrt(Math.Pow((pt.X - cx) / rx, 2) + Math.Pow((pt.Y - cy) / ry, 2));
            double band = t / Math.Max(1.0, Math.Min(rx, ry));
            return Math.Abs(norm - 1.0) <= band;
        }

        bool nearLeft = Math.Abs(pt.X - b.MinX) <= t;
        bool nearRight = Math.Abs(pt.X - b.MaxX) <= t;
        bool nearBottom = Math.Abs(pt.Y - b.MinY) <= t;
        bool nearTop = Math.Abs(pt.Y - b.MaxY) <= t;
        return nearLeft || nearRight || nearBottom || nearTop;
    }

    private static double DistancePointToSegment(PdfPoint p, PdfPoint a, PdfPoint b)
    {
        double dx = b.X - a.X;
        double dy = b.Y - a.Y;
        double lenSq = dx * dx + dy * dy;
        if (lenSq < 1e-6)
        {
            return double.Hypot(p.X - a.X, p.Y - a.Y);
        }

        double proj = Math.Clamp(((p.X - a.X) * dx + (p.Y - a.Y) * dy) / lenSq, 0.0, 1.0);
        return double.Hypot(p.X - (a.X + proj * dx), p.Y - (a.Y + proj * dy));
    }

    private void OnOverlayRightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        if (_viewModel is null)
        {
            return;
        }

        Windows.Foundation.Point clickDip = e.GetPosition(PointerOverlay);
        ContextMenuSettings settings = ContextMenuConfigService.GetSettings();
        double fontSize = settings.ItemFontSize;
        var transparentBrush = new SolidColorBrush(Colors.Transparent);

        var flyout = new Flyout
        {
            ShouldConstrainToRootBounds = false,
            FlyoutPresenterStyle = (Style)Application.Current.Resources["AcrylicFlyoutPresenterStyle"],
            SystemBackdrop = new DesktopAcrylicBackdrop()
        };

        var rootGrid = new Grid
        {
            Width = settings.MenuWidth,
            MaxHeight = settings.MenuMaxHeight,
            RowSpacing = 4
        };
        rootGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        rootGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var itemsStack = new StackPanel { Spacing = 2 };

        Button CreateMenuActionButton(string glyph, string label, bool isEnabled, Action onClick)
        {
            var contentGrid = new Grid { ColumnSpacing = 10 };
            contentGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(18) });
            contentGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            var icon = new FontIcon
            {
                Glyph = glyph,
                FontSize = Math.Max(12, fontSize),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            var text = new TextBlock
            {
                Text = label,
                FontSize = fontSize,
                TextTrimming = TextTrimming.CharacterEllipsis,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(icon, 0);
            Grid.SetColumn(text, 1);
            contentGrid.Children.Add(icon);
            contentGrid.Children.Add(text);

            var btn = new Button
            {
                Content = contentGrid,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(8, 6, 8, 6),
                CornerRadius = new CornerRadius(5),
                Background = transparentBrush,
                BorderThickness = new Thickness(0),
                IsEnabled = isEnabled
            };
            btn.Click += (_, _) =>
            {
                flyout.Hide();
                onClick();
            };
            return btn;
        }

        foreach (ContextMenuItemConfig cfg in settings.Items)
        {
            if (!cfg.IsVisible)
            {
                continue;
            }

            switch (cfg.Action)
            {
                case ContextMenuActionId.CopyText:
                    itemsStack.Children.Add(CreateMenuActionButton(
                        "\uE8C8",
                        cfg.Label,
                        _viewModel.CanCopyText && !string.IsNullOrEmpty(_selectedText),
                        CopySelectedTextToClipboard));
                    break;

                case ContextMenuActionId.HighlightSelection:
                {
                    var row = new Grid { Padding = new Thickness(8, 5, 6, 5), ColumnSpacing = 8 };
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(18) });
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

                    var icon = new FontIcon { Glyph = "\uE7E6", FontSize = Math.Max(12, fontSize), VerticalAlignment = VerticalAlignment.Center };
                    var label = new TextBlock { Text = cfg.Label, FontSize = fontSize, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
                    var dots = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, VerticalAlignment = VerticalAlignment.Center };

                    var palette = new (string Name, PdfAnnotationColor Color)[]
                    {
                        ("Yellow", PdfAnnotationColor.Yellow),
                        ("Green", PdfAnnotationColor.Green),
                        ("Cyan", PdfAnnotationColor.Cyan),
                        ("Pink", PdfAnnotationColor.Pink),
                        ("Red", PdfAnnotationColor.Red),
                        ("Orange", PdfAnnotationColor.Orange)
                    };
                    foreach ((string name, PdfAnnotationColor col) in palette)
                    {
                        PdfAnnotationColor captured = col;
                        var swatch = new Button
                        {
                            Width = 16,
                            Height = 16,
                            MinWidth = 16,
                            MinHeight = 16,
                            Padding = new Thickness(0),
                            CornerRadius = new CornerRadius(8),
                            Background = new SolidColorBrush(Color.FromArgb(255, col.R, col.G, col.B)),
                            BorderBrush = new SolidColorBrush(Color.FromArgb(90, 100, 100, 100)),
                            BorderThickness = new Thickness(1),
                            IsEnabled = _viewModel.CanAnnotate
                        };
                        ToolTipService.SetToolTip(swatch, $"Highlight ({name})");
                        swatch.Click += (_, _) =>
                        {
                            flyout.Hide();
                            _viewModel.HighlightColor = captured;
                            if (_selectionRects.Count > 0)
                            {
                                var hl = new HighlightAnnotationModel
                                {
                                    PageIndex = _pageIndex,
                                    QuadRects = _selectionRects.ToList(),
                                    Color = captured,
                                    Opacity = _viewModel.HighlightOpacity
                                };
                                _selectionRects = Array.Empty<PdfRect>();
                                _selectedText = string.Empty;
                                RedrawSelectionAndCaret();
                                _viewModel.AddAnnotationWithUndo(hl);
                            }
                            else
                            {
                                _viewModel.ActiveTool = PdfAnnotationTool.Highlight;
                            }
                        };
                        dots.Children.Add(swatch);
                    }

                    Grid.SetColumn(icon, 0);
                    Grid.SetColumn(label, 1);
                    Grid.SetColumn(dots, 2);
                    row.Children.Add(icon);
                    row.Children.Add(label);
                    row.Children.Add(dots);
                    itemsStack.Children.Add(row);
                    break;
                }

                case ContextMenuActionId.QuickPen:
                {
                    var row = new Grid { Padding = new Thickness(8, 5, 6, 5), ColumnSpacing = 8 };
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(18) });
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

                    var icon = new FontIcon { Glyph = "\uEE56", FontSize = Math.Max(12, fontSize), VerticalAlignment = VerticalAlignment.Center };
                    var label = new TextBlock { Text = cfg.Label, FontSize = fontSize, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
                    var dots = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5, VerticalAlignment = VerticalAlignment.Center };

                    for (int pIdx = 0; pIdx < _viewModel.PenPresets.Count; pIdx++)
                    {
                        int capturedIdx = pIdx;
                        PenPreset preset = _viewModel.PenPresets[capturedIdx];
                        var pBtn = new Button
                        {
                            Width = 18,
                            Height = 18,
                            MinWidth = 18,
                            MinHeight = 18,
                            Padding = new Thickness(0),
                            CornerRadius = new CornerRadius(9),
                            Background = new SolidColorBrush(Color.FromArgb(255, preset.Color.R, preset.Color.G, preset.Color.B)),
                            BorderBrush = new SolidColorBrush(Color.FromArgb(110, 150, 150, 150)),
                            BorderThickness = new Thickness(1),
                            IsEnabled = _viewModel.CanAnnotate
                        };
                        ToolTipService.SetToolTip(pBtn, $"{preset.Name} ({preset.StrokeWidth:0.#}pt)");
                        pBtn.Click += (_, _) =>
                        {
                            flyout.Hide();
                            _viewModel.SelectPenPreset(capturedIdx, activateTool: true);
                        };
                        dots.Children.Add(pBtn);
                    }

                    Grid.SetColumn(icon, 0);
                    Grid.SetColumn(label, 1);
                    Grid.SetColumn(dots, 2);
                    row.Children.Add(icon);
                    row.Children.Add(label);
                    row.Children.Add(dots);
                    itemsStack.Children.Add(row);
                    break;
                }

                case ContextMenuActionId.QuickShapes:
                {
                    var row = new Grid { Padding = new Thickness(8, 4, 6, 4), ColumnSpacing = 8 };
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(18) });
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

                    var icon = new FontIcon { Glyph = "\uF158", FontSize = Math.Max(12, fontSize), VerticalAlignment = VerticalAlignment.Center };
                    var label = new TextBlock { Text = cfg.Label, FontSize = fontSize, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
                    var shapeBtns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 3, VerticalAlignment = VerticalAlignment.Center };

                    Button MakeShapeMini(string glyph, string tip, PdfShapeKind kind)
                    {
                        var b = new Button
                        {
                            Content = new FontIcon { Glyph = glyph, FontSize = 12 },
                            Width = 26,
                            Height = 24,
                            MinWidth = 26,
                            MinHeight = 24,
                            Padding = new Thickness(0),
                            CornerRadius = new CornerRadius(5),
                            Background = transparentBrush,
                            BorderThickness = new Thickness(0),
                            IsEnabled = _viewModel.CanAnnotate
                        };
                        ToolTipService.SetToolTip(b, tip);
                        b.Click += (_, _) =>
                        {
                            flyout.Hide();
                            _viewModel.SelectShape(kind, activateTool: true);
                        };
                        return b;
                    }

                    shapeBtns.Children.Add(MakeShapeMini("\uE739", "Rectangle / Square", PdfShapeKind.Rectangle));
                    shapeBtns.Children.Add(MakeShapeMini("\uEA3A", "Circle / Oval", PdfShapeKind.Ellipse));
                    shapeBtns.Children.Add(MakeShapeMini("\uE72A", "Arrow", PdfShapeKind.Arrow));

                    Grid.SetColumn(icon, 0);
                    Grid.SetColumn(label, 1);
                    Grid.SetColumn(shapeBtns, 2);
                    row.Children.Add(icon);
                    row.Children.Add(label);
                    row.Children.Add(shapeBtns);
                    itemsStack.Children.Add(row);
                    break;
                }

                case ContextMenuActionId.AddTextHere:
                    itemsStack.Children.Add(CreateMenuActionButton(
                        "\uE8D2",
                        cfg.Label,
                        _viewModel.CanAnnotate,
                        () =>
                        {
                            if (GetPageInfo() is { } pageInfo)
                            {
                                _viewModel.ActiveTool = PdfAnnotationTool.Cursor;
                                PlaceFreeTextAtDipPosition(pageInfo, clickDip.X, clickDip.Y, string.Empty, autoFocus: true);
                            }
                        }));
                    break;

                case ContextMenuActionId.PasteImageHere:
                    itemsStack.Children.Add(CreateMenuActionButton(
                        "\uEB9F",
                        cfg.Label,
                        _viewModel.CanAnnotate,
                        () =>
                        {
                            if (GetPageInfo() is { } pageInfo)
                            {
                                PdfPoint pdfPt = pageInfo.DipToPdf(clickDip.X, clickDip.Y, _viewModel.UserRotationDeltaDegrees, _zoomScale);
                                PasteImageAtPointRequested?.Invoke(this, (_pageIndex, pdfPt));
                            }
                        }));
                    break;

                case ContextMenuActionId.AddNoteHere:
                    itemsStack.Children.Add(CreateMenuActionButton(
                        "\uE90A",
                        cfg.Label,
                        _viewModel.CanAnnotate,
                        () =>
                        {
                            if (GetPageInfo() is not { } pageInfo) return;
                            PdfPoint pdfPt = pageInfo.DipToPdf(clickDip.X, clickDip.Y, _viewModel.UserRotationDeltaDegrees, _zoomScale);
                            _viewModel.ActiveTool = PdfAnnotationTool.Cursor;
                            _viewModel.AddAnnotationWithUndo(new StickyNoteAnnotationModel
                            {
                                PageIndex = _pageIndex,
                                X = pdfPt.X,
                                Y = pdfPt.Y,
                                Text = string.Empty,
                                Color = _viewModel.HighlightColor,
                                IsOpen = true
                            });
                        }));
                    break;

                case ContextMenuActionId.CustomTextStamp:
                {
                    string stampText = cfg.CustomText ?? cfg.Label;
                    itemsStack.Children.Add(CreateMenuActionButton(
                        "\uE70F",
                        cfg.Label,
                        _viewModel.CanAnnotate,
                        () =>
                        {
                            if (GetPageInfo() is { } pageInfo)
                            {
                                _viewModel.ActiveTool = PdfAnnotationTool.Cursor;
                                PlaceFreeTextAtDipPosition(pageInfo, clickDip.X, clickDip.Y, stampText, autoFocus: false);
                            }
                        }));
                    break;
                }

                case ContextMenuActionId.ZoomIn:
                    itemsStack.Children.Add(CreateMenuActionButton("\uE8A3", cfg.Label, true, () => _viewModel.ZoomInCommand.Execute(null)));
                    break;

                case ContextMenuActionId.ZoomOut:
                    itemsStack.Children.Add(CreateMenuActionButton("\uE71F", cfg.Label, true, () => _viewModel.ZoomOutCommand.Execute(null)));
                    break;

                case ContextMenuActionId.FitToWidth:
                    itemsStack.Children.Add(CreateMenuActionButton("\uE9A6", cfg.Label, true, () => _viewModel.FitToWidthCommand.Execute(null)));
                    break;

                case ContextMenuActionId.RotateClockwise:
                    itemsStack.Children.Add(CreateMenuActionButton("\uE7AD", cfg.Label, true, () => _viewModel.RotateClockwiseCommand.Execute(null)));
                    break;

                case ContextMenuActionId.ReadAloudFromPage:
                    itemsStack.Children.Add(CreateMenuActionButton("\uE767", cfg.Label, true, () => ReadAloudFromPageRequested?.Invoke(this, _pageIndex)));
                    break;

                case ContextMenuActionId.PrintDocument:
                    itemsStack.Children.Add(CreateMenuActionButton("\uE749", cfg.Label, _viewModel.CanPrint, () => _viewModel.PrintCommand.Execute(null)));
                    break;
            }
        }

        var scroll = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = itemsStack
        };

        // Footer: Edit/Add/Remove button + live corner drag-resize handle
        var footerGrid = new Grid
        {
            BorderBrush = new SolidColorBrush(Color.FromArgb(45, 128, 128, 128)),
            BorderThickness = new Thickness(0, 1, 0, 0),
            Padding = new Thickness(0, 4, 0, 0)
        };
        footerGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        footerGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        Button editMenuBtn = CreateMenuActionButton("\uE713", "Edit, add or remove items...", true, async () =>
        {
            try
            {
                if (XamlRoot is not null)
                {
                    await ContextMenuEditorDialog.ShowAsync(XamlRoot);
                }
            }
            catch (Exception ex)
            {
                App.WriteCrashLog("CustomizeContextMenu", ex);
            }
        });

        var resizeGrip = new Thumb
        {
            Width = 22,
            Height = 24,
            CornerRadius = new CornerRadius(4),
            Background = new SolidColorBrush(Color.FromArgb(24, 128, 128, 128)),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom
        };
        ToolTipService.SetToolTip(resizeGrip, "Drag to resize context menu");
        double currentHeight = settings.MenuMaxHeight;
        resizeGrip.DragStarted += (_, _) =>
        {
            if (rootGrid.ActualHeight > 60)
            {
                currentHeight = rootGrid.ActualHeight;
                rootGrid.Height = currentHeight;
            }
        };
        resizeGrip.DragDelta += (_, args) =>
        {
            rootGrid.Width = Math.Clamp(rootGrid.Width + args.HorizontalChange, ContextMenuConfigService.MinMenuWidth, ContextMenuConfigService.MaxMenuWidth);
            currentHeight = Math.Clamp(currentHeight + args.VerticalChange, ContextMenuConfigService.MinMenuHeight, ContextMenuConfigService.MaxMenuHeight);
            rootGrid.Height = currentHeight;
            rootGrid.MaxHeight = currentHeight;
        };
        resizeGrip.DragCompleted += (_, _) =>
        {
            ContextMenuConfigService.SaveDimensions(rootGrid.Width, rootGrid.MaxHeight);
        };

        Grid.SetColumn(editMenuBtn, 0);
        Grid.SetColumn(resizeGrip, 1);
        footerGrid.Children.Add(editMenuBtn);
        footerGrid.Children.Add(resizeGrip);

        Grid.SetRow(scroll, 0);
        Grid.SetRow(footerGrid, 1);
        rootGrid.Children.Add(scroll);
        rootGrid.Children.Add(footerGrid);

        flyout.Content = rootGrid;
        flyout.ShowAt(PointerOverlay, new FlyoutShowOptions
        {
            Position = clickDip,
            Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft
        });
    }

    private async void OnPageKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_viewModel?.Session is null)
        {
            return;
        }

        bool ctrl = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(CoreVirtualKeyStates.Down);
        bool shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);

        if (ctrl && e.Key == VirtualKey.C && !string.IsNullOrEmpty(_selectedText))
        {
            CopySelectedTextToClipboard();
            e.Handled = true;
            return;
        }

        if (!_viewModel.IsCaretBrowsingEnabled)
        {
            return;
        }

        CaretMoveDirection? direction = e.Key switch
        {
            VirtualKey.Left => ctrl ? CaretMoveDirection.WordLeft : CaretMoveDirection.Left,
            VirtualKey.Right => ctrl ? CaretMoveDirection.WordRight : CaretMoveDirection.Right,
            VirtualKey.Up => CaretMoveDirection.Up,
            VirtualKey.Down => CaretMoveDirection.Down,
            VirtualKey.Home => CaretMoveDirection.LineStart,
            VirtualKey.End => CaretMoveDirection.LineEnd,
            _ => null
        };

        if (e.Key == VirtualKey.Enter && _viewModel.ActiveCaret is { } currentCaret && currentCaret.PageIndex == _pageIndex)
        {
            PdfPoint center = new(
                (currentCaret.CharBounds.Left + currentCaret.CharBounds.Right) / 2.0,
                (currentCaret.CharBounds.Top + currentCaret.CharBounds.Bottom) / 2.0);
            PdfLinkTarget? link = await _viewModel.Session.HitTestLinkAsync(_pageIndex, center.X, center.Y);
            if (link is not null)
            {
                await ActivateLinkTargetAsync(link);
                e.Handled = true;
            }
            return;
        }

        if (direction is null)
        {
            return;
        }

        e.Handled = true;
        _cachedTextLayout ??= await PdfTextLayoutService.GetPageTextLayoutAsync(_viewModel.Session, _pageIndex);
        if (_cachedTextLayout.Characters.Count == 0)
        {
            return;
        }

        CaretPosition cur = _viewModel.ActiveCaret is { } c && c.PageIndex == _pageIndex
            ? c
            : new CaretPosition(_pageIndex, 0, _cachedTextLayout.Characters[0].Bounds);

        int? anchor = shift ? (cur.SelectionAnchorCharIndex ?? cur.CharIndex) : null;
        CaretPosition next = PdfTextLayoutService.MoveCaret(_cachedTextLayout, cur, direction.Value) with
        {
            SelectionAnchorCharIndex = anchor
        };
        _viewModel.ActiveCaret = next;

        if (anchor is { } a)
        {
            (_selectedText, _selectionRects) = await PdfTextLayoutService.GetRangeTextAndRectsAsync(
                _viewModel.Session,
                _pageIndex,
                a,
                next.CharIndex);
        }
        else
        {
            _selectedText = string.Empty;
            _selectionRects = Array.Empty<PdfRect>();
        }

        RedrawSelectionAndCaret();
    }

    private void CopySelectedTextToClipboard()
    {
        if (_viewModel is null || !_viewModel.CanCopyText || string.IsNullOrEmpty(_selectedText))
        {
            return;
        }

        var package = new DataPackage();
        package.SetText(_selectedText);
        Clipboard.SetContent(package);
    }

    private async Task ActivateLinkTargetAsync(PdfLinkTarget link)
    {
        if (link.DestinationPageIndex is { } pageIdx)
        {
            _viewModel?.GoToPageCommand.Execute(pageIdx + 1);
        }
        else if (!string.IsNullOrWhiteSpace(link.Uri) && Uri.TryCreate(link.Uri, UriKind.Absolute, out Uri? uri))
        {
            await Launcher.LaunchUriAsync(uri);
        }
    }
}
