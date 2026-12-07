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
using PdfReader.App.ViewModels;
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
    private readonly HashSet<Guid> _erasedDuringDrag = new();
    private Guid? _pendingFocusFreeTextId;
    private FreeTextAnnotationModel? _activeFreeTextModel;
    private readonly Dictionary<Guid, (Grid Container, TextBox Box, Grid Header, Thumb ResizeThumb, FreeTextAnnotationModel Model, bool Inverted)> _freeTextControls = new();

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
                _freeTextControls.Clear();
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
        InteractiveWidgetsCanvas.IsHitTestVisible = tool == PdfAnnotationTool.Cursor;
        PointerOverlay.ManipulationMode = tool is PdfAnnotationTool.Highlight or PdfAnnotationTool.Draw or PdfAnnotationTool.Erase
            ? ManipulationModes.None
            : ManipulationModes.System;

        ProtectedCursor = tool switch
        {
            PdfAnnotationTool.Highlight or PdfAnnotationTool.AddText => InputSystemCursor.Create(InputSystemCursorShape.IBeam),
            PdfAnnotationTool.Draw or PdfAnnotationTool.Erase or PdfAnnotationTool.AddNote => InputSystemCursor.Create(InputSystemCursorShape.Cross),
            _ => null
        };

        RedrawSelectionAndCaret();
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
            }
        }

        // AcroForm interactive widget overlays
        foreach (PdfFormFieldModel field in _formFields)
        {
            AddFormFieldControl(pageInfo, field);
        }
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
        double w = Math.Clamp(Math.Max(150, dipBounds.Width), 120, Math.Max(150, _dipWidth - 8));
        double h = Math.Clamp(Math.Max(68, dipBounds.Height), 64, Math.Max(68, _dipHeight - 8));
        double left = Math.Clamp(dipBounds.MinX, 0, Math.Max(0, _dipWidth - w));
        double top = Math.Clamp(dipBounds.MinY, 0, Math.Max(0, _dipHeight - h));

        var editBgBrush = new SolidColorBrush(inverted
            ? Color.FromArgb(238, 34, 34, 34)
            : Color.FromArgb(238, 255, 255, 255));
        var idleBgBrush = new SolidColorBrush(model.NativeAnnotIndex >= 0
            ? (inverted ? Color.FromArgb(255, 27, 27, 27) : Colors.White)
            : Colors.Transparent);
        var activeBorderBrush = new SolidColorBrush(Color.FromArgb(190, 0, 120, 212));
        var transparentBrush = new SolidColorBrush(Colors.Transparent);

        var container = new Grid
        {
            Width = w,
            Height = h,
            RequestedTheme = inverted ? ElementTheme.Dark : ElementTheme.Light,
            Background = string.IsNullOrWhiteSpace(model.Text) ? editBgBrush : idleBgBrush,
            BorderBrush = string.IsNullOrWhiteSpace(model.Text) ? activeBorderBrush : transparentBrush,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(4)
        };
        Canvas.SetLeft(container, left);
        Canvas.SetTop(container, top);

        container.RowDefinitions.Add(new RowDefinition { Height = new GridLength(22) });
        container.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

        // Drag handle bar + delete button
        var headerBar = new Grid
        {
            Background = new SolidColorBrush(Color.FromArgb(215, 0, 120, 212)),
            Padding = new Thickness(6, 0, 2, 0),
            CornerRadius = new CornerRadius(3, 3, 0, 0)
        };
        var dragHint = new FontIcon
        {
            Glyph = "\uE76F",
            FontSize = 11,
            Foreground = new SolidColorBrush(Colors.White),
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Center
        };
        var headerTitle = new TextBlock
        {
            Text = "Text",
            FontSize = 11,
            Foreground = new SolidColorBrush(Colors.White),
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(18, 0, 0, 0)
        };
        var deleteBtn = new Button
        {
            Content = new FontIcon { Glyph = "\uE711", FontSize = 10, Foreground = new SolidColorBrush(Colors.White) },
            Padding = new Thickness(4, 2, 4, 2),
            MinWidth = 20,
            MinHeight = 18,
            Background = transparentBrush,
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Center
        };
        ToolTipService.SetToolTip(headerBar, "Drag to move text box");
        ToolTipService.SetToolTip(deleteBtn, "Delete text box");
        deleteBtn.Click += (_, _) => _viewModel.DeleteAnnotationWithUndo(model);
        headerBar.Children.Add(dragHint);
        headerBar.Children.Add(headerTitle);
        headerBar.Children.Add(deleteBtn);

        double dragStartX = 0, dragStartY = 0;
        bool dragging = false;
        PdfRect boundsBeforeDrag = model.Bounds;
        headerBar.PointerPressed += (_, e) =>
        {
            if (!_viewModel.CanAnnotate) return;
            dragging = true;
            boundsBeforeDrag = model.Bounds;
            var pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            headerBar.CapturePointer(e.Pointer);
            e.Handled = true;
        };
        headerBar.PointerMoved += (_, e) =>
        {
            if (!dragging) return;
            var pt = e.GetCurrentPoint(InteractiveWidgetsCanvas).Position;
            double dx = pt.X - dragStartX;
            double dy = pt.Y - dragStartY;
            dragStartX = pt.X;
            dragStartY = pt.Y;
            Canvas.SetLeft(container, Math.Clamp(Canvas.GetLeft(container) + dx, 0, Math.Max(0, _dipWidth - container.Width)));
            Canvas.SetTop(container, Math.Clamp(Canvas.GetTop(container) + dy, 0, Math.Max(0, _dipHeight - container.Height)));
        };
        headerBar.PointerReleased += (_, e) =>
        {
            if (!dragging) return;
            dragging = false;
            headerBar.ReleasePointerCapture(e.Pointer);
            double l = Canvas.GetLeft(container);
            double t = Canvas.GetTop(container);
            PdfRect newPdfBounds = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + container.Width, t + container.Height), rot, _zoomScale);
            _viewModel.RecordFreeTextEditWithUndo(model, boundsBeforeDrag, newPdfBounds, model.Text, model.Text, notifyOnInitialExecute: false);
        };

        var textBox = new TextBox
        {
            Text = model.Text,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = 32,
            Padding = new Thickness(6, 4, 14, 4),
            BorderThickness = new Thickness(0),
            PlaceholderText = "Type text...",
            IsReadOnly = !_viewModel.CanAnnotate
        };
        ApplyFreeTextVisualStyle(textBox, model, inverted);
        AutomationProperties.SetName(textBox, "Added text annotation");

        // Bottom-right resize thumb
        var resizeThumb = new Thumb
        {
            Width = 14,
            Height = 14,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
            Background = new SolidColorBrush(Color.FromArgb(200, 0, 120, 212)),
            CornerRadius = new CornerRadius(2, 0, 3, 0)
        };
        ToolTipService.SetToolTip(resizeThumb, "Drag to resize");
        PdfRect boundsBeforeResize = model.Bounds;
        resizeThumb.DragStarted += (_, _) => boundsBeforeResize = model.Bounds;
        resizeThumb.DragDelta += (_, e) =>
        {
            double curLeft = Canvas.GetLeft(container);
            double curTop = Canvas.GetTop(container);
            container.Width = Math.Clamp(container.Width + e.HorizontalChange, 110, Math.Max(110, _dipWidth - curLeft));
            container.Height = Math.Clamp(container.Height + e.VerticalChange, 56, Math.Max(56, _dipHeight - curTop));
        };
        resizeThumb.DragCompleted += (_, _) =>
        {
            double l = Canvas.GetLeft(container);
            double t = Canvas.GetTop(container);
            PdfRect newPdfBounds = pageInfo.DipRectToPdfRect(new PdfRect(l, t, l + container.Width, t + container.Height), rot, _zoomScale);
            _viewModel.RecordFreeTextEditWithUndo(model, boundsBeforeResize, newPdfBounds, model.Text, model.Text, notifyOnInitialExecute: false);
        };

        bool isFocused = false;
        bool isHovered = false;
        void UpdateChromeVisibility()
        {
            bool showChrome = isFocused || isHovered || string.IsNullOrWhiteSpace(textBox.Text);
            headerBar.Opacity = showChrome ? 1.0 : 0.0;
            headerBar.IsHitTestVisible = showChrome;
            resizeThumb.Opacity = showChrome ? 1.0 : 0.0;
            resizeThumb.IsHitTestVisible = showChrome;
            container.BorderBrush = showChrome ? activeBorderBrush : transparentBrush;
            container.Background = showChrome ? editBgBrush : idleBgBrush;
        }

        UpdateChromeVisibility();
        container.PointerEntered += (_, _) =>
        {
            isHovered = true;
            UpdateChromeVisibility();
        };
        container.PointerExited += (_, _) =>
        {
            isHovered = false;
            UpdateChromeVisibility();
        };

        string committedText = model.Text;
        textBox.GotFocus += (_, _) =>
        {
            isFocused = true;
            _activeFreeTextModel = model;
            UpdateChromeVisibility();
        };
        textBox.TextChanged += (_, _) =>
        {
            model.Text = textBox.Text;
            model.IsModified = true;
            _viewModel.MarkUnsavedWithoutRedraw();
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

        Grid.SetRow(headerBar, 0);
        Grid.SetRow(textBox, 1);
        Grid.SetRow(resizeThumb, 1);
        container.Children.Add(headerBar);
        container.Children.Add(textBox);
        container.Children.Add(resizeThumb);

        InteractiveWidgetsCanvas.Children.Add(container);
        _freeTextControls[model.Id] = (container, textBox, headerBar, resizeThumb, model, inverted);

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
            ? Color.FromArgb(150, 210, 210, 210)
            : Color.FromArgb(150, 90, 90, 90));
        var transparentBrush = new SolidColorBrush(Colors.Transparent);

        double fontDip = Math.Max(9.0, model.FontSize * _zoomScale);
        double extraPadY = Math.Max(0.0, (Math.Clamp(model.LineSpacing, 1.0, 2.5) - 1.0) * 6.0);
        textBox.FontSize = fontDip;
        textBox.Padding = new Thickness(6, 4 + extraPadY, 14, 4 + extraPadY);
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

        bool actAsDraw = _viewModel.ActiveTool == PdfAnnotationTool.Draw ||
                         (pp.PointerDeviceType == PointerDeviceType.Pen && _viewModel.ActiveTool == PdfAnnotationTool.Cursor);

        if (actAsDraw)
        {
            if (!_viewModel.CanAnnotate)
            {
                return;
            }

            _liveInkPoints.Clear();
            float pressure = pp.PointerDeviceType == PointerDeviceType.Pen ? pp.Properties.Pressure : 0.5f;
            _liveInkPoints.Add(new InkStrokePoint(pdfPt.X, pdfPt.Y, pressure));

            _liveInkPolyline = new Polyline
            {
                Stroke = new SolidColorBrush(Color.FromArgb(_viewModel.InkColor.A, _viewModel.InkColor.R, _viewModel.InkColor.G, _viewModel.InkColor.B)),
                StrokeThickness = Math.Max(1.0, _viewModel.InkStrokeWidth * _zoomScale * (0.6 + pressure * 0.8)),
                StrokeLineJoin = PenLineJoin.Round,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round
            };
            _liveInkPolyline.Points.Add(pp.Position);
            AnnotationInkCanvas.Children.Add(_liveInkPolyline);
            return;
        }

        if (_viewModel.ActiveTool == PdfAnnotationTool.AddText)
        {
            _isPointerDown = false;
            PointerOverlay.ReleasePointerCapture(e.Pointer);
            e.Handled = true;
            if (_viewModel.CanAnnotate)
            {
                double boxW = Math.Clamp(220.0 * _zoomScale, 150.0, Math.Max(150.0, _dipWidth - 8.0));
                double boxH = Math.Clamp(76.0 * _zoomScale, 68.0, Math.Max(68.0, _dipHeight - 8.0));
                double left = Math.Clamp(pp.Position.X - 6.0, 4.0, Math.Max(4.0, _dipWidth - boxW - 4.0));
                double top = Math.Clamp(pp.Position.Y - 22.0, 4.0, Math.Max(4.0, _dipHeight - boxH - 4.0));

                PdfRect pdfBounds = pageInfo.DipRectToPdfRect(
                    new PdfRect(left, top, left + boxW, top + boxH),
                    _viewModel.UserRotationDeltaDegrees,
                    _zoomScale);

                var model = new FreeTextAnnotationModel
                {
                    PageIndex = _pageIndex,
                    Bounds = pdfBounds,
                    Text = string.Empty,
                    FontSize = _viewModel.FreeTextFontSize,
                    TextColor = _viewModel.FreeTextColor,
                    LineSpacing = _viewModel.FreeTextLineSpacing
                };
                _pendingFocusFreeTextId = model.Id;
                _viewModel.ActiveTool = PdfAnnotationTool.Cursor;
                _viewModel.AddAnnotationWithUndo(model);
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

            if (_liveInkPoints.Count > 0)
            {
                var ink = new InkAnnotationModel
                {
                    PageIndex = _pageIndex,
                    Strokes = { new List<InkStrokePoint>(_liveInkPoints) },
                    Color = _viewModel.InkColor,
                    StrokeWidth = _viewModel.InkStrokeWidth
                };
                _liveInkPoints.Clear();
                _viewModel.AddAnnotationWithUndo(ink);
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
        if (_liveInkPolyline is not null)
        {
            AnnotationInkCanvas.Children.Remove(_liveInkPolyline);
            _liveInkPolyline = null;
        }
        _liveInkPoints.Clear();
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
                _ => annot.GetBoundingBox().Contains(pdfPt.X, pdfPt.Y, hitTolerance)
            };

            if (hit)
            {
                _erasedDuringDrag.Add(annot.Id);
                _viewModel.DeleteAnnotationWithUndo(annot);
            }
        }
    }

    private void OnOverlayRightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        if (_viewModel is null)
        {
            return;
        }

        var menu = new MenuFlyout
        {
            ShouldConstrainToRootBounds = false,
            MenuFlyoutPresenterStyle = (Style)Application.Current.Resources["AcrylicMenuFlyoutPresenterStyle"],
            SystemBackdrop = new DesktopAcrylicBackdrop()
        };

        var copyItem = new MenuFlyoutItem
        {
            Text = "Copy",
            Icon = new FontIcon { Glyph = "\uE8C8" },
            IsEnabled = _viewModel.CanCopyText && !string.IsNullOrEmpty(_selectedText)
        };
        copyItem.Click += (_, _) => CopySelectedTextToClipboard();
        menu.Items.Add(copyItem);

        var highlightSub = new MenuFlyoutSubItem
        {
            Text = "Highlight",
            Icon = new FontIcon { Glyph = "\uE7E6" },
            IsEnabled = _viewModel.CanAnnotate && _selectionRects.Count > 0
        };
        var palette = new (string Name, PdfAnnotationColor Color)[]
        {
            ("Yellow", PdfAnnotationColor.Yellow),
            ("Green", PdfAnnotationColor.Green),
            ("Cyan", PdfAnnotationColor.Cyan),
            ("Pink", PdfAnnotationColor.Pink),
            ("Red", PdfAnnotationColor.Red)
        };
        foreach ((string name, PdfAnnotationColor color) in palette)
        {
            var swatchItem = new MenuFlyoutItem
            {
                Text = name,
                Icon = new FontIcon
                {
                    Glyph = "\uE91F",
                    Foreground = new SolidColorBrush(Color.FromArgb(255, color.R, color.G, color.B))
                }
            };
            swatchItem.Click += (_, _) =>
            {
                if (_selectionRects.Count == 0) return;
                _viewModel.HighlightColor = color;
                var hl = new HighlightAnnotationModel
                {
                    PageIndex = _pageIndex,
                    QuadRects = _selectionRects.ToList(),
                    Color = color,
                    Opacity = _viewModel.HighlightOpacity
                };
                _selectionRects = Array.Empty<PdfRect>();
                _selectedText = string.Empty;
                RedrawSelectionAndCaret();
                _viewModel.AddAnnotationWithUndo(hl);
            };
            highlightSub.Items.Add(swatchItem);
        }
        menu.Items.Add(highlightSub);

        var addNoteItem = new MenuFlyoutItem
        {
            Text = "Add comment",
            Icon = new FontIcon { Glyph = "\uE90A" },
            IsEnabled = _viewModel.CanAnnotate
        };
        addNoteItem.Click += (_, _) =>
        {
            if (GetPageInfo() is not { } pageInfo) return;
            var pt = e.GetPosition(PointerOverlay);
            PdfPoint pdfPt = pageInfo.DipToPdf(pt.X, pt.Y, _viewModel.UserRotationDeltaDegrees, _zoomScale);
            _viewModel.AddAnnotationWithUndo(new StickyNoteAnnotationModel
            {
                PageIndex = _pageIndex,
                X = pdfPt.X,
                Y = pdfPt.Y,
                Text = string.Empty,
                Color = _viewModel.HighlightColor,
                IsOpen = true
            });
        };
        menu.Items.Add(addNoteItem);

        menu.Items.Add(new MenuFlyoutSeparator());

        var readAloudItem = new MenuFlyoutItem
        {
            Text = "Read aloud from this page",
            Icon = new FontIcon { Glyph = "\uE767" }
        };
        readAloudItem.Click += (_, _) => ReadAloudFromPageRequested?.Invoke(this, _pageIndex);
        menu.Items.Add(readAloudItem);

        menu.ShowAt(PointerOverlay, e.GetPosition(PointerOverlay));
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
