using Microsoft.UI;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using PdfReader.App.Services;
using PdfReader.App.ViewModels;
using PdfReader.App.Views.Controls;
using PdfReader.App.Views.Dialogs;
using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using PdfReader.Core.Services;
using System.ComponentModel;
using System.Runtime.InteropServices.WindowsRuntime;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;
using Windows.System;
using Windows.UI;
using Windows.UI.Core;
using PdfZoomMode = PdfReader.Core.Models.ZoomMode;

namespace PdfReader.App.Views;

public sealed partial class PdfTabPage : UserControl
{
    private readonly record struct PageLayoutSlot(int PageIndex, double Left, double Top, double Width, double Height);

    private readonly Dictionary<int, PdfPageView> _activePageViews = new();
    private readonly Queue<PdfPageView> _recycledPool = new();
    private readonly List<PageLayoutSlot> _layoutSlots = new();
    private ReadAloudService? _readAloudService;
    private PdfTabViewModel? _attachedViewModel;
    private PropertyChangedEventHandler? _vmPropertyChangedHandler;
    private PropertyChangedEventHandler? _readAloudPropertyChangedHandler;
    private EventHandler? _viewportRefreshHandler;
    private EventHandler<int>? _scrollToPageHandler;
    private EventHandler<SearchMatch>? _navMatchHandler;
    private EventHandler<int>? _pageOverlayHandler;
    private EventHandler<int>? _pageRenderInvalidatedHandler;
    private EventHandler? _pasteImageHandler;
    private EventHandler? _openFileHandler;
    private EventHandler? _saveHandler;
    private EventHandler? _saveAsHandler;
    private EventHandler? _printHandler;
    private EventHandler? _sigHandler;
    private EventHandler? _readAloudReqHandler;
    private EventHandler? _focusSearchHandler;

    private readonly DispatcherTimer _resizeDebounceTimer;
    private readonly DispatcherTimer _fullscreenPillTimer;
    private double _effectiveDipScale = 1.0;
    private double _lastViewportW = -1;
    private double _lastViewportH = -1;
    private bool _suppressScrollSync;
    private bool _isFullScreen;
    private bool _isToolbarPinned = true;
    private bool _disposedForTabClose;
    private bool _isDraggingFloatingBar;
    private Windows.Foundation.Point _floatingBarDragStart;
    private double _floatingBarOriginX;
    private double _floatingBarOriginY;
    private BookmarkItem? _selectedBookmark;
    private EventHandler? _libraryChangedHandler;
    private static double _savedSidePaneWidth = LoadSavedSidePaneWidth();

    public PdfTabViewModel ViewModel
    {
        get => (PdfTabViewModel)DataContext;
        set
        {
            DetachViewModelEvents();
            DataContext = value;
            AttachViewModelEvents();
            Bindings.Update();
        }
    }

    public event EventHandler? OpenFileRequested;
    public event EventHandler<string>? OpenSpecificFileRequested;
    public event EventHandler? HomeTabRequested;
    public event EventHandler? NewTabRequested;
    public event EventHandler? CloseTabRequested;
    public event EventHandler? SaveRequested;
    public event EventHandler? SaveAsRequested;
    public event EventHandler? PrintRequested;
    public event EventHandler? SignatureDialogRequested;
    public event EventHandler? ToggleFullscreenRequested;
    public event EventHandler<bool>? PinToolbarChangedRequested;
    public event EventHandler<AppThemeMode>? AppThemeChangeRequested;

    public PdfTabPage()
    {
        InitializeComponent();
        DataContext = new PdfTabViewModel();

        string logoPngPath = Path.Combine(AppContext.BaseDirectory, "Assets", "Square44x44Logo.png");
        if (File.Exists(logoPngPath))
        {
            WelcomeAppIcon.Source = new BitmapImage(new Uri(logoPngPath));
        }

        MainSplitView.OpenPaneLength = _savedSidePaneWidth;

        _libraryChangedHandler = (_, _) =>
        {
            DispatcherQueue.TryEnqueue(() =>
            {
                if (!_disposedForTabClose)
                {
                    RefreshHomeLibraryUi();
                }
            });
        };
        PdfLibraryIndexService.Shared.LibraryChanged += _libraryChangedHandler;

        _resizeDebounceTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(55) };
        _resizeDebounceTimer.Tick += (_, _) =>
        {
            _resizeDebounceTimer.Stop();
            RebuildLayoutAndRenderVisible();
        };

        _fullscreenPillTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3.2) };
        _fullscreenPillTimer.Tick += (_, _) =>
        {
            _fullscreenPillTimer.Stop();
            FullscreenOverlayPill.Visibility = Visibility.Collapsed;
        };

        Loaded += (_, _) =>
        {
            if (!_disposedForTabClose && _attachedViewModel is null && ViewModel is not null)
            {
                AttachViewModelEvents();
            }
            RefreshHomeLibraryUi();
        };
        ActualThemeChanged += (_, _) =>
        {
            SetToolbarAutoHideState(_isFullScreen, _isToolbarPinned);
            RefreshHomeLibraryUi();
        };
        Unloaded += (_, _) =>
        {
            _resizeDebounceTimer.Stop();
            _fullscreenPillTimer.Stop();
            DetachViewModelEvents();
        };
    }

    public void DetachForDisposal()
    {
        _disposedForTabClose = true;
        _resizeDebounceTimer.Stop();
        _fullscreenPillTimer.Stop();
        if (_libraryChangedHandler is not null)
        {
            PdfLibraryIndexService.Shared.LibraryChanged -= _libraryChangedHandler;
            _libraryChangedHandler = null;
        }
        DetachViewModelEvents();
    }

    private void AttachViewModelEvents()
    {
        if (ViewModel is null)
        {
            return;
        }

        _readAloudService?.Dispose();
        _readAloudService = new ReadAloudService(ViewModel.ReadAloud, DispatcherQueue);
        _readAloudService.NavigateToPageRequested += (_, pageIdx) => ScrollToPage(pageIdx);

        _attachedViewModel = ViewModel;
        _vmPropertyChangedHandler = (_, e) =>
        {
            if (e.PropertyName is nameof(PdfTabViewModel.ActiveTool) or
                nameof(PdfTabViewModel.HasDocument) or
                nameof(PdfTabViewModel.IsFreehandHighlighter) or
                nameof(PdfTabViewModel.ActiveShapeKind) or
                nameof(PdfTabViewModel.SelectedPenPresetIndex) or
                nameof(PdfTabViewModel.SelectedHighlighterPresetIndex) or
                nameof(PdfTabViewModel.InkColor) or
                nameof(PdfTabViewModel.HighlightColor))
            {
                SyncActiveToolUi();
            }
            else if (e.PropertyName is nameof(PdfTabViewModel.ViewMode))
            {
                SyncViewModeMenuItems();
            }
            else if (e.PropertyName is nameof(PdfTabViewModel.FreeTextFontSize) or
                     nameof(PdfTabViewModel.FreeTextColor) or
                     nameof(PdfTabViewModel.FreeTextLineSpacing))
            {
                foreach (PdfPageView pv in _activePageViews.Values)
                {
                    pv.ApplyStyleToFocusedFreeText();
                }
            }
        };
        _attachedViewModel.PropertyChanged += _vmPropertyChangedHandler;

        ReadAloudControl.ViewModel = _attachedViewModel.ReadAloud;
        _readAloudPropertyChangedHandler = (_, e) =>
        {
            if (e.PropertyName is nameof(ReadAloudViewModel.ActiveSentenceRects) or
                nameof(ReadAloudViewModel.ActiveWordRects) or
                nameof(ReadAloudViewModel.IsActive))
            {
                foreach (PdfPageView pv in _activePageViews.Values)
                {
                    pv.RedrawReadAloudHighlights();
                }
            }
        };
        _attachedViewModel.ReadAloud.PropertyChanged += _readAloudPropertyChangedHandler;

        _viewportRefreshHandler = (_, _) => RebuildLayoutAndRenderVisible();
        _scrollToPageHandler = (_, pageIdx) => ScrollToPage(pageIdx);
        _navMatchHandler = (_, match) => NavigateToSearchMatch(match);
        _pageOverlayHandler = async (_, pageIdx) =>
        {
            try
            {
                if (_activePageViews.TryGetValue(pageIdx, out PdfPageView? pv))
                {
                    await pv.RefreshOverlaysAsync();
                }
            }
            catch (Exception ex)
            {
                App.WriteCrashLog("PageOverlayChanged", ex);
            }
        };
        _pageRenderInvalidatedHandler = async (_, pageIdx) =>
        {
            try
            {
                if (_activePageViews.TryGetValue(pageIdx, out PdfPageView? pv))
                {
                    await pv.ForceReRenderAsync();
                }
            }
            catch (Exception ex)
            {
                App.WriteCrashLog("PageRenderInvalidated", ex);
            }
        };
        _pasteImageHandler = async (_, _) =>
        {
            try
            {
                await PasteImageFromClipboardAsync();
            }
            catch (Exception ex)
            {
                App.WriteCrashLog("PasteImageRequested", ex);
            }
        };
        _openFileHandler = (_, _) => OpenFileRequested?.Invoke(this, EventArgs.Empty);
        _saveHandler = (_, _) => SaveRequested?.Invoke(this, EventArgs.Empty);
        _saveAsHandler = (_, _) => SaveAsRequested?.Invoke(this, EventArgs.Empty);
        _printHandler = (_, _) => PrintRequested?.Invoke(this, EventArgs.Empty);
        _sigHandler = (_, _) => SignatureDialogRequested?.Invoke(this, EventArgs.Empty);
        _readAloudReqHandler = async (_, _) =>
        {
            try
            {
                await ToggleReadAloudFromPageAsync(ViewModel.CurrentPage - 1);
            }
            catch (Exception ex)
            {
                App.WriteCrashLog("ReadAloudRequested", ex);
            }
        };
        _focusSearchHandler = (_, _) =>
        {
            SearchInputBox.Focus(FocusState.Programmatic);
            SearchInputBox.SelectAll();
        };

        _attachedViewModel.ViewportRefreshRequested += _viewportRefreshHandler;
        _attachedViewModel.ScrollToPageRequested += _scrollToPageHandler;
        _attachedViewModel.NavigateToSearchMatchRequested += _navMatchHandler;
        _attachedViewModel.PageOverlayChanged += _pageOverlayHandler;
        _attachedViewModel.PageRenderInvalidated += _pageRenderInvalidatedHandler;
        _attachedViewModel.PasteImageRequested += _pasteImageHandler;
        _attachedViewModel.OpenFileRequested += _openFileHandler;
        _attachedViewModel.SaveRequested += _saveHandler;
        _attachedViewModel.SaveAsRequested += _saveAsHandler;
        _attachedViewModel.PrintRequested += _printHandler;
        _attachedViewModel.SignatureDialogRequested += _sigHandler;
        _attachedViewModel.ReadAloudRequested += _readAloudReqHandler;
        _attachedViewModel.FocusSearchBoxRequested += _focusSearchHandler;

        RebuildLayoutAndRenderVisible();
        SyncActiveToolUi();
        SyncViewModeMenuItems();
    }

    private void DetachViewModelEvents()
    {
        if (_attachedViewModel is not null)
        {
            if (_vmPropertyChangedHandler is not null)
                _attachedViewModel.PropertyChanged -= _vmPropertyChangedHandler;
            if (_readAloudPropertyChangedHandler is not null)
                _attachedViewModel.ReadAloud.PropertyChanged -= _readAloudPropertyChangedHandler;
            if (_viewportRefreshHandler is not null)
                _attachedViewModel.ViewportRefreshRequested -= _viewportRefreshHandler;
            if (_scrollToPageHandler is not null)
                _attachedViewModel.ScrollToPageRequested -= _scrollToPageHandler;
            if (_navMatchHandler is not null)
                _attachedViewModel.NavigateToSearchMatchRequested -= _navMatchHandler;
            if (_pageOverlayHandler is not null)
                _attachedViewModel.PageOverlayChanged -= _pageOverlayHandler;
            if (_pageRenderInvalidatedHandler is not null)
                _attachedViewModel.PageRenderInvalidated -= _pageRenderInvalidatedHandler;
            if (_pasteImageHandler is not null)
                _attachedViewModel.PasteImageRequested -= _pasteImageHandler;
            if (_openFileHandler is not null)
                _attachedViewModel.OpenFileRequested -= _openFileHandler;
            if (_saveHandler is not null)
                _attachedViewModel.SaveRequested -= _saveHandler;
            if (_saveAsHandler is not null)
                _attachedViewModel.SaveAsRequested -= _saveAsHandler;
            if (_printHandler is not null)
                _attachedViewModel.PrintRequested -= _printHandler;
            if (_sigHandler is not null)
                _attachedViewModel.SignatureDialogRequested -= _sigHandler;
            if (_readAloudReqHandler is not null)
                _attachedViewModel.ReadAloudRequested -= _readAloudReqHandler;
            if (_focusSearchHandler is not null)
                _attachedViewModel.FocusSearchBoxRequested -= _focusSearchHandler;
        }

        _attachedViewModel = null;
        _vmPropertyChangedHandler = null;
        _readAloudPropertyChangedHandler = null;
        _readAloudService?.Dispose();
        _readAloudService = null;
    }

    private void SyncViewModeMenuItems()
    {
        if (ViewModel is null)
        {
            return;
        }

        ViewSinglePageItem.IsChecked = ViewModel.ViewMode == PageViewMode.SinglePage;
        ViewTwoPageItem.IsChecked = ViewModel.ViewMode == PageViewMode.TwoPage;
        ViewTwoPageCoverItem.IsChecked = ViewModel.ViewMode == PageViewMode.TwoPageWithCover;
    }

    private void SyncActiveToolUi()
    {
        if (ViewModel is null)
        {
            return;
        }

        PdfAnnotationTool tool = ViewModel.ActiveTool;
        HighlightToolButton.IsChecked = tool == PdfAnnotationTool.Highlight;
        DrawToolButton.IsChecked = tool == PdfAnnotationTool.Draw;
        ShapesToolButton.IsChecked = ViewModel.IsShapeToolActive;
        EraseToolButton.IsChecked = tool == PdfAnnotationTool.Erase;
        AddTextToolButton.IsChecked = tool == PdfAnnotationTool.AddText;
        AddNoteToolButton.IsChecked = tool == PdfAnnotationTool.AddNote;

        ShapesToolIcon.Glyph = ViewModel.ActiveShapeKind switch
        {
            PdfShapeKind.Ellipse => "\uEA3A",
            PdfShapeKind.Arrow => "\uE72A",
            _ => "\uF158"
        };

        // Sync floating quick-annotation bar states & live swatch colors
        FloatCursorBtn.IsChecked = tool == PdfAnnotationTool.Cursor;
        FloatHighlighter1Btn.IsChecked = tool == PdfAnnotationTool.Highlight && ViewModel.SelectedHighlighterPresetIndex == 0;
        FloatHighlighter2Btn.IsChecked = tool == PdfAnnotationTool.Highlight && ViewModel.SelectedHighlighterPresetIndex == 1;
        FloatPen1Btn.IsChecked = tool == PdfAnnotationTool.Draw && ViewModel.SelectedPenPresetIndex == 0;
        FloatPen2Btn.IsChecked = tool == PdfAnnotationTool.Draw && ViewModel.SelectedPenPresetIndex == 1;
        FloatEraserBtn.IsChecked = tool == PdfAnnotationTool.Erase;
        FloatRectBtn.IsChecked = tool == PdfAnnotationTool.ShapeRectangle;
        FloatArrowBtn.IsChecked = tool == PdfAnnotationTool.ShapeArrow;
        FloatAddTextBtn.IsChecked = tool == PdfAnnotationTool.AddText;

        if (ViewModel.HighlighterPresets.Count >= 2)
        {
            PdfAnnotationColor h1 = ViewModel.HighlighterPresets[0].Color;
            PdfAnnotationColor h2 = ViewModel.HighlighterPresets[1].Color;
            FloatHighlighter1Dot.Background = new SolidColorBrush(Color.FromArgb(255, h1.R, h1.G, h1.B));
            FloatHighlighter2Dot.Background = new SolidColorBrush(Color.FromArgb(255, h2.R, h2.G, h2.B));
        }

        if (ViewModel.PenPresets.Count >= 2)
        {
            PdfAnnotationColor p1 = ViewModel.PenPresets[0].Color;
            PdfAnnotationColor p2 = ViewModel.PenPresets[1].Color;
            FloatPen1Dot.Background = new SolidColorBrush(Color.FromArgb(255, p1.R, p1.G, p1.B));
            FloatPen2Dot.Background = new SolidColorBrush(Color.FromArgb(255, p2.R, p2.G, p2.B));
        }

        foreach (PdfPageView pv in _activePageViews.Values)
        {
            pv.OnActiveToolChanged();
        }

        if (!ViewModel.HasDocument || tool == PdfAnnotationTool.Cursor)
        {
            ActiveToolHintBanner.Visibility = Visibility.Collapsed;
            return;
        }

        ActiveToolHintText.Text = tool switch
        {
            PdfAnnotationTool.Highlight => ViewModel.IsFreehandHighlighter
                ? "Freehand Highlighter — drag freely to highlight (Esc to finish)"
                : "Highlight — drag over text or an area to highlight (Esc to finish)",
            PdfAnnotationTool.AddText => "Write on PDF — click anywhere on a page to start typing (Esc to finish)",
            PdfAnnotationTool.Draw => "Draw — drag to ink on the page (Esc to finish)",
            PdfAnnotationTool.ShapeRectangle => "Rectangle — drag to draw; drag shape to move or resize (Shift for square, Esc to finish)",
            PdfAnnotationTool.ShapeEllipse => "Circle — drag to draw; drag shape to move or resize (Shift for circle, Esc to finish)",
            PdfAnnotationTool.ShapeArrow => "Arrow — drag to draw; drag shaft or endpoints to move/reshape (Shift snaps 45°)",
            PdfAnnotationTool.Erase => "Erase — click or drag over any new or saved highlight, ink, shape, image, or text",
            PdfAnnotationTool.AddNote => "Add comment — click on a page to place a comment note",
            _ => string.Empty
        };
        ActiveToolHintBanner.Visibility = Visibility.Visible;
    }

    public void SetToolbarAutoHideState(bool isFullscreen, bool isPinned)
    {
        _isFullScreen = isFullscreen;
        _isToolbarPinned = isPinned;
        PinToolbarMenuItem.IsChecked = isPinned;

        if (isFullscreen)
        {
            Grid.SetRow(TopToolbarHost, 1);
            TopToolbarHost.VerticalAlignment = VerticalAlignment.Top;
            TopToolbarHost.Margin = new Thickness(20, 12, 20, 0);
            TopToolbarHost.CornerRadius = new CornerRadius(10);
            TopToolbarHost.BorderThickness = new Thickness(1);
            TopToolbarHost.Background = ToolbarAcrylicProxy.Background;
            TopToolbarHost.Shadow = new ThemeShadow();
            TopToolbarHost.Visibility = isPinned ? Visibility.Visible : Visibility.Collapsed;

            FullscreenButtonIcon.Glyph = "\uE73F";
            ToolTipService.SetToolTip(FullscreenButton, "Exit full screen (Ctrl+F11 / F11 / Esc)");
            FullscreenMenuItem.Text = "Exit full screen (Ctrl+F11 / F11)";

            bool isDarkApp = ActualTheme == ElementTheme.Dark ||
                             (ActualTheme == ElementTheme.Default && Application.Current.RequestedTheme == ApplicationTheme.Dark);
            DocumentScrollViewer.Background = new SolidColorBrush(
                isDarkApp ? Color.FromArgb(255, 18, 18, 20) : Color.FromArgb(255, 228, 231, 236));

            if (!isPinned)
            {
                FullscreenOverlayPill.Visibility = Visibility.Visible;
                _fullscreenPillTimer.Stop();
                _fullscreenPillTimer.Start();
            }
            else
            {
                _fullscreenPillTimer.Stop();
                FullscreenOverlayPill.Visibility = Visibility.Collapsed;
            }
        }
        else
        {
            Grid.SetRow(TopToolbarHost, 0);
            TopToolbarHost.VerticalAlignment = VerticalAlignment.Stretch;
            TopToolbarHost.Margin = new Thickness(0);
            TopToolbarHost.CornerRadius = new CornerRadius(0);
            TopToolbarHost.BorderThickness = new Thickness(0, 0, 0, 1);
            TopToolbarHost.Background = ToolbarLayerProxy.Background;
            TopToolbarHost.Shadow = null;
            TopToolbarHost.Visibility = isPinned ? Visibility.Visible : Visibility.Collapsed;

            FullscreenButtonIcon.Glyph = "\uE740";
            ToolTipService.SetToolTip(FullscreenButton, "Full screen (Ctrl+F11 / F11)");
            FullscreenMenuItem.Text = "Full screen (Ctrl+F11 / F11)";

            DocumentScrollViewer.Background = ViewportLayerAltProxy.Background;
            _fullscreenPillTimer.Stop();
            FullscreenOverlayPill.Visibility = Visibility.Collapsed;
        }
    }

    public bool IsToolActive(PdfAnnotationTool current, string expectedName) =>
        Enum.TryParse<PdfAnnotationTool>(expectedName, out var expected) && current == expected;

    public string FormatPerm(bool allowed) => allowed ? "Allowed" : "Restricted";

    private void RebuildLayoutAndRenderVisible()
    {
        _layoutSlots.Clear();
        PagesHostCanvas.Children.Clear();
        foreach (PdfPageView pv in _activePageViews.Values)
        {
            _recycledPool.Enqueue(pv);
        }
        _activePageViews.Clear();

        if (ViewModel.Session is null || ViewModel.TotalPages == 0)
        {
            return;
        }

        double viewportW = Math.Max(320, DocumentScrollViewer.ViewportWidth > 0 ? DocumentScrollViewer.ViewportWidth : ViewportContainer.ActualWidth);
        double viewportH = Math.Max(320, DocumentScrollViewer.ViewportHeight > 0 ? DocumentScrollViewer.ViewportHeight : ViewportContainer.ActualHeight);
        const double pageGap = 18.0;
        const double pad = 24.0;

        int rot = ViewModel.UserRotationDeltaDegrees;
        double basePtToDip = 96.0 / 72.0;

        // Compute effective zoom scale according to FitToWidth / FitToPage / Custom
        PdfSize firstSize = ViewModel.Session.Pages[0].GetRotatedSize(rot);
        bool twoPageLayout = ViewModel.ViewMode is PageViewMode.TwoPage or PageViewMode.TwoPageWithCover;
        double refWidthDip = (twoPageLayout ? firstSize.Width * 2 + pageGap : firstSize.Width) * basePtToDip;
        double refHeightDip = firstSize.Height * basePtToDip;

        double zoom = ViewModel.ZoomMode switch
        {
            PdfZoomMode.FitToWidth => Math.Clamp((viewportW - pad * 2) / Math.Max(1, refWidthDip), 0.25, 4.0),
            PdfZoomMode.FitToPage => Math.Clamp(Math.Min((viewportW - pad * 2) / Math.Max(1, refWidthDip), (viewportH - pad * 2) / Math.Max(1, refHeightDip)), 0.25, 4.0),
            _ => ViewModel.ZoomFactor
        };

        if (ViewModel.ZoomMode != PdfZoomMode.Custom && Math.Abs(ViewModel.ZoomFactor - zoom) > 0.005)
        {
            ViewModel.ZoomFactor = zoom;
        }

        _effectiveDipScale = zoom * basePtToDip;

        // Arrange pages in rows according to Single / TwoPage / TwoPageWithCover
        double y = pad;
        double maxRowWidth = 0;
        var rows = new List<List<int>>();

        int idx = 0;
        if (ViewModel.ViewMode == PageViewMode.TwoPageWithCover && ViewModel.TotalPages > 0)
        {
            rows.Add(new List<int> { 0 });
            idx = 1;
        }

        while (idx < ViewModel.TotalPages)
        {
            if (twoPageLayout && idx + 1 < ViewModel.TotalPages)
            {
                rows.Add(new List<int> { idx, idx + 1 });
                idx += 2;
            }
            else
            {
                rows.Add(new List<int> { idx });
                idx += 1;
            }
        }

        var rowWidths = new List<double>(rows.Count);
        foreach (List<int> row in rows)
        {
            double rw = row.Sum(p => ViewModel.Session.Pages[p].GetRotatedSize(rot).Width * _effectiveDipScale) +
                        Math.Max(0, row.Count - 1) * pageGap;
            rowWidths.Add(rw);
            maxRowWidth = Math.Max(maxRowWidth, rw);
        }

        double canvasWidth = Math.Max(viewportW - 16, maxRowWidth + pad * 2);
        for (int r = 0; r < rows.Count; r++)
        {
            List<int> row = rows[r];
            double rw = rowWidths[r];
            double x = Math.Max(pad, (canvasWidth - rw) / 2.0);
            double rowHeight = 0;

            foreach (int pageIndex in row)
            {
                PdfSize sz = ViewModel.Session.Pages[pageIndex].GetRotatedSize(rot);
                double pw = sz.Width * _effectiveDipScale;
                double ph = sz.Height * _effectiveDipScale;
                _layoutSlots.Add(new PageLayoutSlot(pageIndex, x, y, pw, ph));
                x += pw + pageGap;
                rowHeight = Math.Max(rowHeight, ph);
            }

            y += rowHeight + pageGap;
        }

        PagesHostCanvas.Width = canvasWidth;
        PagesHostCanvas.Height = Math.Max(viewportH, y + pad);

        UpdateVisiblePages();
    }

    private void UpdateVisiblePages()
    {
        if (_layoutSlots.Count == 0 || ViewModel.Session is null)
        {
            return;
        }

        double viewTop = DocumentScrollViewer.VerticalOffset;
        double viewHeight = Math.Max(400, DocumentScrollViewer.ViewportHeight);
        double viewBottom = viewTop + viewHeight;
        double buffer = viewHeight * 0.75;

        var visibleSet = new HashSet<int>();
        int bestPageForIndicator = ViewModel.CurrentPage - 1;
        double bestOverlap = -1;

        foreach (PageLayoutSlot slot in _layoutSlots)
        {
            double slotBottom = slot.Top + slot.Height;
            if (slotBottom >= viewTop - buffer && slot.Top <= viewBottom + buffer)
            {
                visibleSet.Add(slot.PageIndex);
            }

            double overlap = Math.Min(viewBottom, slotBottom) - Math.Max(viewTop, slot.Top);
            if (overlap > bestOverlap)
            {
                bestOverlap = overlap;
                bestPageForIndicator = slot.PageIndex;
            }
        }

        // Recycle off-screen page views
        foreach (int activeIdx in _activePageViews.Keys.Where(k => !visibleSet.Contains(k)).ToList())
        {
            PdfPageView pv = _activePageViews[activeIdx];
            PagesHostCanvas.Children.Remove(pv);
            _activePageViews.Remove(activeIdx);
            _recycledPool.Enqueue(pv);
        }

        // Realize visible page views
        foreach (PageLayoutSlot slot in _layoutSlots)
        {
            if (!visibleSet.Contains(slot.PageIndex))
            {
                continue;
            }

            if (!_activePageViews.TryGetValue(slot.PageIndex, out PdfPageView? pv))
            {
                pv = _recycledPool.Count > 0 ? _recycledPool.Dequeue() : new PdfPageView();
                pv.ReadAloudFromPageRequested -= OnPageReadAloudRequested;
                pv.ReadAloudFromPageRequested += OnPageReadAloudRequested;
                pv.PasteImageAtPointRequested -= OnPagePasteImageAtPointRequested;
                pv.PasteImageAtPointRequested += OnPagePasteImageAtPointRequested;
                _activePageViews[slot.PageIndex] = pv;
                PagesHostCanvas.Children.Add(pv);
            }

            Canvas.SetLeft(pv, slot.Left);
            Canvas.SetTop(pv, slot.Top);
            pv.Bind(ViewModel, slot.PageIndex, _effectiveDipScale, slot.Width, slot.Height);
        }

        if (!_suppressScrollSync && bestPageForIndicator >= 0 && ViewModel.CurrentPage != bestPageForIndicator + 1)
        {
            ViewModel.CurrentPage = bestPageForIndicator + 1;
        }
    }

    private void ScrollToPage(int pageIndex)
    {
        if (pageIndex < 0 || pageIndex >= _layoutSlots.Count)
        {
            return;
        }

        PageLayoutSlot slot = _layoutSlots.FirstOrDefault(s => s.PageIndex == pageIndex);
        _suppressScrollSync = true;
        try
        {
            DocumentScrollViewer.ChangeView(null, Math.Max(0, slot.Top - 16), null, disableAnimation: false);
        }
        finally
        {
            _suppressScrollSync = false;
        }
    }

    private void NavigateToSearchMatch(SearchMatch match)
    {
        ScrollToPage(match.PageIndex);
        foreach (PdfPageView pv in _activePageViews.Values)
        {
            pv.RedrawSearchHighlights();
        }
    }

    private async Task ToggleReadAloudFromPageAsync(int startPageIndex)
    {
        if (_readAloudService is null || ViewModel.Session is null)
        {
            return;
        }

        if (ViewModel.ReadAloud.IsActive && startPageIndex == ViewModel.ReadAloud.CurrentPageIndex)
        {
            _readAloudService.TogglePlayPause();
            return;
        }

        IReadOnlyList<ReadingParagraph> paragraphs = await PdfTextLayoutService.BuildReadingParagraphsAsync(
            ViewModel.Session,
            Math.Max(0, startPageIndex));
        if (paragraphs.Count > 0)
        {
            await _readAloudService.StartAsync(paragraphs, 0);
        }
    }

    private async void OnPageReadAloudRequested(object? sender, int pageIndex)
    {
        try
        {
            await ToggleReadAloudFromPageAsync(pageIndex);
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("OnPageReadAloudRequested", ex);
        }
    }

    private void OnDocumentScrollChanged(object sender, ScrollViewerViewChangedEventArgs e) =>
        UpdateVisiblePages();

    private void OnViewportSizeChanged(object sender, SizeChangedEventArgs e)
    {
        if (Math.Abs(e.NewSize.Width - _lastViewportW) < 1.0 &&
            Math.Abs(e.NewSize.Height - _lastViewportH) < 1.0)
        {
            return;
        }
        _lastViewportW = e.NewSize.Width;
        _lastViewportH = e.NewSize.Height;

        // Keep bottom floating bars cleanly separated on narrower viewports or when side pane is open
        bool narrowViewport = e.NewSize.Width < 940;
        FloatingZoomBar.Margin = narrowViewport ? new Thickness(0, 0, 18, 72) : new Thickness(0, 0, 22, 22);
        IndexingStatusPill.Margin = narrowViewport ? new Thickness(18, 0, 0, 72) : new Thickness(22, 0, 0, 22);

        if (ViewModel.ZoomMode is PdfZoomMode.FitToWidth or PdfZoomMode.FitToPage)
        {
            _resizeDebounceTimer.Stop();
            _resizeDebounceTimer.Start();
        }
        else
        {
            UpdateVisiblePages();
        }
    }

    private void OnDocumentPointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        bool ctrl = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(CoreVirtualKeyStates.Down);
        if (!ctrl || !ViewModel.HasDocument)
        {
            return;
        }

        int delta = e.GetCurrentPoint(DocumentScrollViewer).Properties.MouseWheelDelta;
        ViewModel.ZoomMode = PdfZoomMode.Custom;
        double step = delta > 0 ? 1.12 : 1.0 / 1.12;
        ViewModel.ZoomFactor = Math.Clamp(ViewModel.ZoomFactor * step, 0.25, 4.0);
        RebuildLayoutAndRenderVisible();
        e.Handled = true;
    }

    private void OnDocumentManipulationDelta(object sender, ManipulationDeltaRoutedEventArgs e)
    {
        if (Math.Abs(e.Delta.Scale - 1.0f) > 0.005f && ViewModel.HasDocument)
        {
            ViewModel.ZoomMode = PdfZoomMode.Custom;
            ViewModel.ZoomFactor = Math.Clamp(ViewModel.ZoomFactor * e.Delta.Scale, 0.25, 4.0);
            RebuildLayoutAndRenderVisible();
            e.Handled = true;
        }
    }

    private void OnViewportPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_isToolbarPinned)
        {
            return;
        }

        var pt = e.GetCurrentPoint(ViewportContainer).Position;
        if (pt.Y <= 18)
        {
            _fullscreenPillTimer.Stop();
            FullscreenOverlayPill.Visibility = Visibility.Collapsed;
            TopToolbarHost.Visibility = Visibility.Visible;
        }
        else if (pt.Y > 88 && TopToolbarHost.Visibility == Visibility.Visible)
        {
            if (XamlRoot is not null && VisualTreeHelper.GetOpenPopupsForXamlRoot(XamlRoot).Count > 0)
            {
                return;
            }
            if (XamlRoot is not null && FocusManager.GetFocusedElement(XamlRoot) is DependencyObject focused &&
                IsDescendantOf(focused, TopToolbarHost))
            {
                return;
            }
            TopToolbarHost.Visibility = Visibility.Collapsed;
        }
    }

    private static bool IsDescendantOf(DependencyObject element, DependencyObject ancestor)
    {
        DependencyObject? cur = element;
        while (cur is not null)
        {
            if (ReferenceEquals(cur, ancestor))
            {
                return true;
            }
            cur = VisualTreeHelper.GetParent(cur);
        }
        return false;
    }

    private void OnPageJumpKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter && int.TryParse(PageJumpBox.Text, out int page))
        {
            ViewModel.GoToPageCommand.Execute(page);
            e.Handled = true;
        }
    }

    private void OnPageJumpLostFocus(object sender, RoutedEventArgs e)
    {
        if (int.TryParse(PageJumpBox.Text, out int page))
        {
            ViewModel.GoToPageCommand.Execute(page);
        }
        else
        {
            PageJumpBox.Text = ViewModel.CurrentPage.ToString();
        }
    }

    private void OnCustomZoomKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            ViewModel.SetZoomPercentCommand.Execute(CustomZoomBox.Text);
            e.Handled = true;
        }
    }

    private void OnPresetZoomClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string tag })
        {
            ViewModel.SetZoomPercentCommand.Execute(tag);
        }
    }

    private void OnViewModeClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string tag } && Enum.TryParse<PageViewMode>(tag, out var mode))
        {
            ViewModel.ViewMode = mode;
        }
    }

    private void OnHighlightToolClick(object sender, RoutedEventArgs e)
    {
        foreach (PdfPageView pv in _activePageViews.Values)
        {
            if (pv.TryHighlightCurrentSelection())
            {
                SyncActiveToolUi();
                return;
            }
        }

        ViewModel.SelectToolCommand.Execute(PdfAnnotationTool.Highlight);
        SyncActiveToolUi();
    }

    private void OnDrawToolClick(object sender, RoutedEventArgs e)
    {
        ViewModel.SelectToolCommand.Execute(PdfAnnotationTool.Draw);
        SyncActiveToolUi();
    }

    private void OnShapesToolClick(object sender, RoutedEventArgs e)
    {
        if (ViewModel.IsShapeToolActive)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
        else
        {
            ViewModel.SelectShape(ViewModel.ActiveShapeKind, activateTool: true);
        }
        SyncActiveToolUi();
    }

    private void OnShapeKindClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string tag } && Enum.TryParse<PdfShapeKind>(tag, out PdfShapeKind kind))
        {
            ViewModel.SelectShape(kind, activateTool: true);
            SyncActiveToolUi();
            ShapesOptionsFlyout.Hide();
        }
    }

    private void OnShapeSwatchClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string hex })
        {
            ViewModel.ShapeStrokeColor = PdfAnnotationColor.FromHex(hex);
            ViewModel.SelectShape(ViewModel.ActiveShapeKind, activateTool: true);
            SyncActiveToolUi();
            ShapesOptionsFlyout.Hide();
        }
    }

    private void OnPenPresetClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string idxStr } && int.TryParse(idxStr, out int idx))
        {
            ViewModel.SelectPenPreset(idx, activateTool: true);
            SyncActiveToolUi();
            InkOptionsFlyout.Hide();
        }
    }

    private void OnHighlighterPresetClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string idxStr } && int.TryParse(idxStr, out int idx))
        {
            ViewModel.SelectHighlighterPreset(idx, activateTool: true);
            SyncActiveToolUi();
            HighlightOptionsFlyout.Hide();
        }
    }

    private async void OnCustomizeContextMenuClick(object sender, RoutedEventArgs e)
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
            App.WriteCrashLog("OnCustomizeContextMenuClick", ex);
        }
    }

    private void OnEraseToolClick(object sender, RoutedEventArgs e)
    {
        ViewModel.SelectToolCommand.Execute(PdfAnnotationTool.Erase);
        SyncActiveToolUi();
    }

    private void OnAddTextToolClick(object sender, RoutedEventArgs e)
    {
        ViewModel.SelectToolCommand.Execute(PdfAnnotationTool.AddText);
        SyncActiveToolUi();
    }

    private void OnAddNoteToolClick(object sender, RoutedEventArgs e)
    {
        ViewModel.SelectToolCommand.Execute(PdfAnnotationTool.AddNote);
        SyncActiveToolUi();
    }

    private void OnExitToolModeClick(object sender, RoutedEventArgs e) =>
        ViewModel.ActiveTool = PdfAnnotationTool.Cursor;

    // Floating quick-annotation menu bar handlers
    private void OnFloatCursorClick(object sender, RoutedEventArgs e)
    {
        ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        SyncActiveToolUi();
    }

    private void OnFloatHighlighter1Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.ActiveTool == PdfAnnotationTool.Highlight && ViewModel.SelectedHighlighterPresetIndex == 0)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
        else
        {
            ViewModel.SelectHighlighterPreset(0, activateTool: true);
        }
        SyncActiveToolUi();
    }

    private void OnFloatHighlighter2Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.ActiveTool == PdfAnnotationTool.Highlight && ViewModel.SelectedHighlighterPresetIndex == 1)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
        else
        {
            ViewModel.SelectHighlighterPreset(1, activateTool: true);
        }
        SyncActiveToolUi();
    }

    private void OnFloatPen1Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.ActiveTool == PdfAnnotationTool.Draw && ViewModel.SelectedPenPresetIndex == 0)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
        else
        {
            ViewModel.SelectPenPreset(0, activateTool: true);
        }
        SyncActiveToolUi();
    }

    private void OnFloatPen2Click(object sender, RoutedEventArgs e)
    {
        if (ViewModel.ActiveTool == PdfAnnotationTool.Draw && ViewModel.SelectedPenPresetIndex == 1)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
        else
        {
            ViewModel.SelectPenPreset(1, activateTool: true);
        }
        SyncActiveToolUi();
    }

    private void OnFloatEraserClick(object sender, RoutedEventArgs e)
    {
        ViewModel.SelectToolCommand.Execute(PdfAnnotationTool.Erase);
        SyncActiveToolUi();
    }

    private void OnFloatRectangleClick(object sender, RoutedEventArgs e)
    {
        if (ViewModel.ActiveTool == PdfAnnotationTool.ShapeRectangle)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
        else
        {
            ViewModel.SelectShape(PdfShapeKind.Rectangle, activateTool: true);
        }
        SyncActiveToolUi();
    }

    private void OnFloatArrowClick(object sender, RoutedEventArgs e)
    {
        if (ViewModel.ActiveTool == PdfAnnotationTool.ShapeArrow)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
        else
        {
            ViewModel.SelectShape(PdfShapeKind.Arrow, activateTool: true);
        }
        SyncActiveToolUi();
    }

    private void OnFloatAddTextClick(object sender, RoutedEventArgs e)
    {
        ViewModel.SelectToolCommand.Execute(PdfAnnotationTool.AddText);
        SyncActiveToolUi();
    }

    private void OnHomeButtonClick(object sender, RoutedEventArgs e) =>
        HomeTabRequested?.Invoke(this, EventArgs.Empty);

    private void OnTabPagePreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (ViewModel is null || !ViewModel.HasDocument)
        {
            return;
        }

        // Never interfere when typing inside Write-on-PDF, Search, Page Jump, Sticky Notes, Forms, or Dialogs
        if (IsTextInputFocused())
        {
            return;
        }

        bool ctrl = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(CoreVirtualKeyStates.Down);
        bool alt = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Menu).HasFlag(CoreVirtualKeyStates.Down);
        bool shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
        if (ctrl || alt || shift)
        {
            return;
        }

        switch (e.Key)
        {
            case VirtualKey.Number1:
            case VirtualKey.NumberPad1:
                OnFloatCursorClick(this, new RoutedEventArgs());
                e.Handled = true;
                break;

            case VirtualKey.Number2:
            case VirtualKey.NumberPad2:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatHighlighter1Click(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;

            case VirtualKey.Number3:
            case VirtualKey.NumberPad3:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatHighlighter2Click(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;

            case VirtualKey.Number4:
            case VirtualKey.NumberPad4:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatPen1Click(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;

            case VirtualKey.Number5:
            case VirtualKey.NumberPad5:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatPen2Click(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;

            case VirtualKey.Number6:
            case VirtualKey.NumberPad6:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatEraserClick(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;

            case VirtualKey.Number7:
            case VirtualKey.NumberPad7:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatRectangleClick(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;

            case VirtualKey.Number8:
            case VirtualKey.NumberPad8:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatArrowClick(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;

            case VirtualKey.Number9:
            case VirtualKey.NumberPad9:
                if (ViewModel.CanAnnotate)
                {
                    OnFloatAddTextClick(this, new RoutedEventArgs());
                    e.Handled = true;
                }
                break;
        }
    }

    private bool IsTextInputFocused()
    {
        if (_activePageViews.Values.Any(pv => pv.HasFocusedFreeText))
        {
            return true;
        }

        if (XamlRoot is null)
        {
            return false;
        }

        object? focused = FocusManager.GetFocusedElement(XamlRoot);
        if (focused is TextBox or PasswordBox or RichEditBox or AutoSuggestBox or NumberBox or ComboBox)
        {
            return true;
        }

        if (focused is DependencyObject dep)
        {
            DependencyObject? cur = dep;
            while (cur is not null)
            {
                if (cur is TextBox or PasswordBox or RichEditBox or AutoSuggestBox or NumberBox or ContentDialog)
                {
                    return true;
                }
                cur = VisualTreeHelper.GetParent(cur);
            }
        }

        return false;
    }

    private void OnFloatingBarDragPressed(object sender, PointerRoutedEventArgs e)
    {
        _isDraggingFloatingBar = true;
        _floatingBarDragStart = e.GetCurrentPoint(ViewportContainer).Position;
        _floatingBarOriginX = FloatingBarTransform.X;
        _floatingBarOriginY = FloatingBarTransform.Y;
        FloatingBarDragHandle.CapturePointer(e.Pointer);
        e.Handled = true;
    }

    private void OnFloatingBarDragMoved(object sender, PointerRoutedEventArgs e)
    {
        if (!_isDraggingFloatingBar)
        {
            return;
        }

        Windows.Foundation.Point pos = e.GetCurrentPoint(ViewportContainer).Position;
        double dx = pos.X - _floatingBarDragStart.X;
        double dy = pos.Y - _floatingBarDragStart.Y;
        double maxX = Math.Max(0, (ViewportContainer.ActualWidth - FloatingAnnotationBar.ActualWidth) / 2.0 - 8);
        double maxUp = Math.Max(0, ViewportContainer.ActualHeight - 90);
        FloatingBarTransform.X = Math.Clamp(_floatingBarOriginX + dx, -maxX, maxX);
        FloatingBarTransform.Y = Math.Clamp(_floatingBarOriginY + dy, -maxUp, 14);
        e.Handled = true;
    }

    private void OnFloatingBarDragReleased(object sender, PointerRoutedEventArgs e)
    {
        if (!_isDraggingFloatingBar)
        {
            return;
        }
        _isDraggingFloatingBar = false;
        FloatingBarDragHandle.ReleasePointerCapture(e.Pointer);
        e.Handled = true;
    }

    private void OnFloatingBarDragDoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        FloatingBarTransform.X = 0;
        FloatingBarTransform.Y = 0;
        e.Handled = true;
    }

    private async void OnPagePasteImageAtPointRequested(object? sender, (int PageIndex, PdfPoint PdfPos) args)
    {
        try
        {
            await PasteImageFromClipboardAsync(args.PageIndex, args.PdfPos);
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("OnPagePasteImageAtPointRequested", ex);
        }
    }

    public async Task PasteImageFromClipboardAsync(int? explicitPageIndex = null, PdfPoint? explicitPdfCenter = null)
    {
        if (!ViewModel.CanAnnotate || ViewModel.Session is null || ViewModel.Session.PageCount == 0)
        {
            return;
        }

        DataPackageView? content;
        try
        {
            content = Clipboard.GetContent();
        }
        catch
        {
            content = null;
        }

        if (content is null)
        {
            ShowTransientBanner("Clipboard is empty — copy an image or screenshot first.");
            return;
        }

        byte[]? bgraPixels = null;
        int pixelW = 0;
        int pixelH = 0;

        if (content.Contains(StandardDataFormats.Bitmap))
        {
            RandomAccessStreamReference bmpRef = await content.GetBitmapAsync();
            using IRandomAccessStreamWithContentType stream = await bmpRef.OpenReadAsync();
            (bgraPixels, pixelW, pixelH) = await DecodeStreamToPremultipliedBgraAsync(stream);
        }
        else if (content.Contains(StandardDataFormats.StorageItems))
        {
            IReadOnlyList<IStorageItem> items = await content.GetStorageItemsAsync();
            foreach (IStorageItem item in items)
            {
                if (item is StorageFile file)
                {
                    string ext = Path.GetExtension(file.Name).ToLowerInvariant();
                    if (ext is ".png" or ".jpg" or ".jpeg" or ".bmp" or ".gif" or ".webp" or ".tif" or ".tiff")
                    {
                        using IRandomAccessStream stream = await file.OpenAsync(FileAccessMode.Read);
                        (bgraPixels, pixelW, pixelH) = await DecodeStreamToPremultipliedBgraAsync(stream);
                        break;
                    }
                }
            }
        }

        if (bgraPixels is null || pixelW <= 0 || pixelH <= 0)
        {
            ShowTransientBanner("No image found in clipboard — copy an image or take a screenshot first.");
            return;
        }

        int pageIdx = explicitPageIndex ?? Math.Clamp(ViewModel.CurrentPage - 1, 0, ViewModel.Session.PageCount - 1);
        PdfPageInfo pageInfo = ViewModel.Session.Pages[pageIdx];

        double targetW = Math.Min(pageInfo.WidthPoints * 0.45, Math.Max(96.0, pixelW * 0.48));
        double aspect = pixelH / (double)pixelW;
        double targetH = targetW * aspect;
        if (targetH > pageInfo.HeightPoints * 0.55)
        {
            targetH = pageInfo.HeightPoints * 0.55;
            targetW = targetH / aspect;
        }

        double centerX;
        double centerY;
        if (explicitPdfCenter is { } pt)
        {
            centerX = pt.X;
            centerY = pt.Y;
        }
        else
        {
            centerX = pageInfo.WidthPoints / 2.0;
            centerY = pageInfo.HeightPoints / 2.0;
            // Place near the vertical center of the user's current scroll viewport on this page
            PageLayoutSlot slot = _layoutSlots.FirstOrDefault(s => s.PageIndex == pageIdx);
            if (slot.Height > 0 && DocumentScrollViewer.ViewportHeight > 0)
            {
                double visibleMidDipY = (DocumentScrollViewer.VerticalOffset + DocumentScrollViewer.ViewportHeight / 2.0) - slot.Top;
                double clampedDipY = Math.Clamp(visibleMidDipY, 40, Math.Max(40, slot.Height - 40));
                double clampedDipX = slot.Width / 2.0;
                PdfPoint visiblePdf = pageInfo.DipToPdf(clampedDipX, clampedDipY, ViewModel.UserRotationDeltaDegrees, _effectiveDipScale);
                centerX = visiblePdf.X;
                centerY = visiblePdf.Y;
            }
        }

        double minX = Math.Clamp(centerX - targetW / 2.0, 12.0, Math.Max(12.0, pageInfo.WidthPoints - targetW - 12.0));
        double minY = Math.Clamp(centerY - targetH / 2.0, 12.0, Math.Max(12.0, pageInfo.HeightPoints - targetH - 12.0));
        var bounds = new PdfRect(minX, minY + targetH, minX + targetW, minY);

        var imgAnnot = new ImageAnnotationModel
        {
            PageIndex = pageIdx,
            Bounds = bounds,
            BgraPixels = bgraPixels,
            PixelWidth = pixelW,
            PixelHeight = pixelH,
            Opacity = 1.0
        };

        ViewModel.AddAnnotationWithUndo(imgAnnot);
        if (ViewModel.ActiveTool != PdfAnnotationTool.Cursor)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
        }
    }

    private static async Task<(byte[]? Pixels, int Width, int Height)> DecodeStreamToPremultipliedBgraAsync(IRandomAccessStream stream)
    {
        BitmapDecoder decoder = await BitmapDecoder.CreateAsync(stream);
        uint origW = decoder.PixelWidth;
        uint origH = decoder.PixelHeight;
        if (origW == 0 || origH == 0)
        {
            return (null, 0, 0);
        }

        const uint maxDim = 1600;
        uint scaledW = origW;
        uint scaledH = origH;
        if (origW > maxDim || origH > maxDim)
        {
            double ratio = Math.Min(maxDim / (double)origW, maxDim / (double)origH);
            scaledW = Math.Max(1, (uint)Math.Round(origW * ratio));
            scaledH = Math.Max(1, (uint)Math.Round(origH * ratio));
        }

        var transform = new BitmapTransform
        {
            ScaledWidth = scaledW,
            ScaledHeight = scaledH,
            InterpolationMode = BitmapInterpolationMode.Fant
        };

        PixelDataProvider provider = await decoder.GetPixelDataAsync(
            BitmapPixelFormat.Bgra8,
            BitmapAlphaMode.Premultiplied,
            transform,
            ExifOrientationMode.RespectExifOrientation,
            ColorManagementMode.DoNotColorManage);

        byte[] pixels = provider.DetachPixelData();
        return (pixels, (int)scaledW, (int)scaledH);
    }

    private void ShowTransientBanner(string message)
    {
        ActiveToolHintText.Text = message;
        ActiveToolHintBanner.Visibility = Visibility.Visible;
        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2.6) };
        timer.Tick += (_, _) =>
        {
            timer.Stop();
            SyncActiveToolUi();
        };
        timer.Start();
    }

    private void OnHighlightSwatchClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string hex })
        {
            ViewModel.HighlightColor = PdfAnnotationColor.FromHex(hex);
            bool highlightedSelection = false;
            foreach (PdfPageView pv in _activePageViews.Values)
            {
                if (pv.TryHighlightCurrentSelection())
                {
                    highlightedSelection = true;
                    break;
                }
            }

            if (!highlightedSelection)
            {
                ViewModel.ActiveTool = PdfAnnotationTool.Highlight;
            }
            HighlightOptionsFlyout.Hide();
        }
    }

    private void OnInkSwatchClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string hex })
        {
            ViewModel.InkColor = PdfAnnotationColor.FromHex(hex);
            ViewModel.ActiveTool = PdfAnnotationTool.Draw;
            InkOptionsFlyout.Hide();
        }
    }

    private void OnFreeTextColorClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string hex })
        {
            ViewModel.FreeTextColor = PdfAnnotationColor.FromHex(hex);
            if (!_activePageViews.Values.Any(pv => pv.HasFocusedFreeText))
            {
                ViewModel.ActiveTool = PdfAnnotationTool.AddText;
            }
            FreeTextOptionsFlyout.Hide();
        }
    }

    private void OnSelectBookmarksPaneClick(object sender, RoutedEventArgs e)
    {
        BookmarksPane.Visibility = Visibility.Visible;
        ThumbnailsList.Visibility = Visibility.Collapsed;
        SignaturesPane.Visibility = Visibility.Collapsed;
    }

    private void OnSelectThumbnailsPaneClick(object sender, RoutedEventArgs e)
    {
        BookmarksPane.Visibility = Visibility.Collapsed;
        ThumbnailsList.Visibility = Visibility.Visible;
        SignaturesPane.Visibility = Visibility.Collapsed;
    }

    private void OnSelectSignaturesPaneClick(object sender, RoutedEventArgs e)
    {
        BookmarksPane.Visibility = Visibility.Collapsed;
        ThumbnailsList.Visibility = Visibility.Collapsed;
        SignaturesPane.Visibility = Visibility.Visible;
    }

    private void OnBookmarkInvoked(TreeView sender, TreeViewItemInvokedEventArgs args)
    {
        if (args.InvokedItem is BookmarkItem bm)
        {
            SetSelectedBookmark(bm);
            if (bm.TargetPageIndex is { } pageIdx)
            {
                ViewModel.GoToPageCommand.Execute(pageIdx + 1);
            }
        }
    }

    private void SetSelectedBookmark(BookmarkItem? bookmark)
    {
        _selectedBookmark = bookmark;
        bool hasSel = bookmark is not null;
        EditBookmarkBtn.IsEnabled = hasSel;
        MoveBookmarkUpBtn.IsEnabled = hasSel;
        MoveBookmarkDownBtn.IsEnabled = hasSel;
        RemoveBookmarkBtn.IsEnabled = hasSel;
    }

    private void RefreshBookmarksTree()
    {
        BookmarksTree.ItemsSource = null;
        BookmarksTree.ItemsSource = ViewModel.Bookmarks;
        if (_selectedBookmark is not null && !ContainsBookmark(ViewModel.Bookmarks, _selectedBookmark))
        {
            SetSelectedBookmark(null);
        }
    }

    private static bool ContainsBookmark(IEnumerable<BookmarkItem> list, BookmarkItem target)
    {
        foreach (BookmarkItem b in list)
        {
            if (ReferenceEquals(b, target) || ContainsBookmark(b.Children, target))
            {
                return true;
            }
        }
        return false;
    }

    private async void OnAddBookmarkClick(object sender, RoutedEventArgs e)
    {
        try
        {
            await ShowBookmarkEditDialogAsync(existing: null, defaultParent: _selectedBookmark);
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("OnAddBookmarkClick", ex);
        }
    }

    private async void OnEditBookmarkClick(object sender, RoutedEventArgs e)
    {
        if (_selectedBookmark is null)
        {
            return;
        }

        try
        {
            await ShowBookmarkEditDialogAsync(existing: _selectedBookmark, defaultParent: null);
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("OnEditBookmarkClick", ex);
        }
    }

    private void OnMoveBookmarkUpClick(object sender, RoutedEventArgs e)
    {
        if (_selectedBookmark is not null && ViewModel.MoveBookmarkItem(_selectedBookmark, -1))
        {
            RefreshBookmarksTree();
        }
    }

    private void OnMoveBookmarkDownClick(object sender, RoutedEventArgs e)
    {
        if (_selectedBookmark is not null && ViewModel.MoveBookmarkItem(_selectedBookmark, +1))
        {
            RefreshBookmarksTree();
        }
    }

    private void OnRemoveBookmarkClick(object sender, RoutedEventArgs e)
    {
        if (_selectedBookmark is not null && ViewModel.RemoveBookmarkItem(_selectedBookmark))
        {
            SetSelectedBookmark(null);
            RefreshBookmarksTree();
        }
    }

    private void OnBookmarkRightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        if (!ViewModel.HasDocument)
        {
            return;
        }

        BookmarkItem? hitBookmark = null;
        DependencyObject? cur = e.OriginalSource as DependencyObject;
        while (cur is not null)
        {
            if (cur is FrameworkElement fe && fe.DataContext is BookmarkItem bm)
            {
                hitBookmark = bm;
                break;
            }
            cur = VisualTreeHelper.GetParent(cur);
        }

        if (hitBookmark is not null)
        {
            SetSelectedBookmark(hitBookmark);
        }

        var flyout = new MenuFlyout
        {
            ShouldConstrainToRootBounds = false,
            MenuFlyoutPresenterStyle = (Style)Application.Current.Resources["AcrylicMenuFlyoutPresenterStyle"],
            SystemBackdrop = new DesktopAcrylicBackdrop()
        };

        var addTopItem = new MenuFlyoutItem { Text = "Add section at current page...", Icon = new FontIcon { Glyph = "\uE710" } };
        addTopItem.Click += async (_, _) => await ShowBookmarkEditDialogAsync(existing: null, defaultParent: null);
        flyout.Items.Add(addTopItem);

        if (hitBookmark is not null)
        {
            BookmarkItem target = hitBookmark;
            var addChildItem = new MenuFlyoutItem { Text = "Add sub-section...", Icon = new FontIcon { Glyph = "\uE8F4" } };
            addChildItem.Click += async (_, _) => await ShowBookmarkEditDialogAsync(existing: null, defaultParent: target, forceUnderParent: true);
            flyout.Items.Add(addChildItem);

            var editItem = new MenuFlyoutItem { Text = "Edit title & page...", Icon = new FontIcon { Glyph = "\uE70F" } };
            editItem.Click += async (_, _) => await ShowBookmarkEditDialogAsync(existing: target, defaultParent: null);
            flyout.Items.Add(editItem);

            flyout.Items.Add(new MenuFlyoutSeparator());

            var upItem = new MenuFlyoutItem { Text = "Move up", Icon = new FontIcon { Glyph = "\uE70E" } };
            upItem.Click += (_, _) => { if (ViewModel.MoveBookmarkItem(target, -1)) RefreshBookmarksTree(); };
            flyout.Items.Add(upItem);

            var downItem = new MenuFlyoutItem { Text = "Move down", Icon = new FontIcon { Glyph = "\uE70D" } };
            downItem.Click += (_, _) => { if (ViewModel.MoveBookmarkItem(target, +1)) RefreshBookmarksTree(); };
            flyout.Items.Add(downItem);

            var delItem = new MenuFlyoutItem { Text = "Remove", Icon = new FontIcon { Glyph = "\uE74D" } };
            delItem.Click += (_, _) =>
            {
                if (ViewModel.RemoveBookmarkItem(target))
                {
                    if (ReferenceEquals(_selectedBookmark, target)) SetSelectedBookmark(null);
                    RefreshBookmarksTree();
                }
            };
            flyout.Items.Add(delItem);
        }

        flyout.ShowAt(BookmarksTree, e.GetPosition(BookmarksTree));
        e.Handled = true;
    }

    private async Task ShowBookmarkEditDialogAsync(BookmarkItem? existing, BookmarkItem? defaultParent, bool forceUnderParent = false)
    {
        if (XamlRoot is null || !ViewModel.HasDocument)
        {
            return;
        }

        bool isEdit = existing is not null;
        var titleBox = new TextBox
        {
            Header = "Section / Bookmark title",
            PlaceholderText = "e.g. Chapter 1: Introduction",
            Text = existing?.Title ?? $"Page {ViewModel.CurrentPage}"
        };

        var pageBox = new NumberBox
        {
            Header = $"Target page (1 – {Math.Max(1, ViewModel.TotalPages)})",
            Minimum = 1,
            Maximum = Math.Max(1, ViewModel.TotalPages),
            Value = existing?.TargetPageIndex is { } idx ? idx + 1 : ViewModel.CurrentPage,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline
        };

        CheckBox? addAsChildCheck = null;
        if (!isEdit && defaultParent is not null)
        {
            addAsChildCheck = new CheckBox
            {
                Content = $"Add as sub-section under \"{defaultParent.Title}\"",
                IsChecked = forceUnderParent
            };
        }

        var panel = new StackPanel { Spacing = 10, MinWidth = 340 };
        panel.Children.Add(titleBox);
        panel.Children.Add(pageBox);
        if (addAsChildCheck is not null)
        {
            panel.Children.Add(addAsChildCheck);
        }

        var dialog = new ContentDialog
        {
            Title = isEdit ? "Edit Contents Item" : "Add to Contents",
            Content = panel,
            PrimaryButtonText = isEdit ? "Save" : "Add",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = XamlRoot
        };

        ContentDialogResult res = await dialog.ShowAsync();
        if (res != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(titleBox.Text))
        {
            return;
        }

        int pageNum = double.IsNaN(pageBox.Value)
            ? ViewModel.CurrentPage
            : Math.Clamp((int)Math.Round(pageBox.Value), 1, Math.Max(1, ViewModel.TotalPages));

        if (isEdit && existing is not null)
        {
            ViewModel.UpdateBookmarkItem(existing, titleBox.Text, pageNum);
        }
        else
        {
            BookmarkItem? parent = addAsChildCheck?.IsChecked == true ? defaultParent : null;
            ViewModel.AddBookmarkItem(titleBox.Text, pageNum, parent);
        }

        RefreshBookmarksTree();
    }

    // Resizable Contents / Pages / Security side pane
    private void OnSidePaneResizeDragDelta(object sender, DragDeltaEventArgs e)
    {
        double next = Math.Clamp(MainSplitView.OpenPaneLength + e.HorizontalChange, 220.0, 560.0);
        MainSplitView.OpenPaneLength = next;
        _savedSidePaneWidth = next;
        SaveSidePaneWidth(next);
    }

    private void OnSidePaneResizePointerEntered(object sender, PointerRoutedEventArgs e)
    {
        SidePaneResizeThumb.Background = new SolidColorBrush(Color.FromArgb(110, 0, 120, 212));
        ProtectedCursor = InputSystemCursor.Create(InputSystemCursorShape.SizeWestEast);
    }

    private void OnSidePaneResizePointerExited(object sender, PointerRoutedEventArgs e)
    {
        SidePaneResizeThumb.Background = new SolidColorBrush(Colors.Transparent);
        ProtectedCursor = null;
    }

    private static string SidePaneWidthConfigPath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "PdfReader",
        "pane-width.txt");

    private static double LoadSavedSidePaneWidth()
    {
        try
        {
            if (File.Exists(SidePaneWidthConfigPath) &&
                double.TryParse(File.ReadAllText(SidePaneWidthConfigPath).Trim(), System.Globalization.CultureInfo.InvariantCulture, out double w))
            {
                return Math.Clamp(w, 220.0, 560.0);
            }
        }
        catch { }
        return 304.0;
    }

    private static void SaveSidePaneWidth(double width)
    {
        try
        {
            string? dir = Path.GetDirectoryName(SidePaneWidthConfigPath);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            File.WriteAllText(SidePaneWidthConfigPath, Math.Round(width).ToString(System.Globalization.CultureInfo.InvariantCulture));
        }
        catch { }
    }

    // Home UI Indexed Library
    private void OnHomeSearchTextChanged(object sender, TextChangedEventArgs e) => RefreshHomeLibraryUi();

    private void OnClearLibraryCacheClick(object sender, RoutedEventArgs e)
    {
        PdfLibraryIndexService.Shared.ClearAllCache(keepLibraryList: true);
        RefreshHomeLibraryUi();
    }

    private void RefreshHomeLibraryUi()
    {
        if (HomeLibraryGridView is null)
        {
            return;
        }

        IReadOnlyList<PdfLibraryEntry> all = PdfLibraryIndexService.Shared.GetLibraryEntries();
        string query = HomeSearchBox?.Text?.Trim() ?? string.Empty;
        List<PdfLibraryEntry> filtered = string.IsNullOrEmpty(query)
            ? all.ToList()
            : all.Where(e =>
                e.FileName.Contains(query, StringComparison.OrdinalIgnoreCase) ||
                e.FilePath.Contains(query, StringComparison.OrdinalIgnoreCase)).ToList();

        int indexedCount = all.Count(e => e.IsIndexed);
        long cacheBytes = PdfLibraryIndexService.Shared.GetTotalCacheBytes();
        HomeCacheSummaryText.Text = $"{indexedCount} of {all.Count} indexed  ·  {FormatBytes(cacheBytes)} cache";

        HomeLibraryGridView.Items.Clear();
        foreach (PdfLibraryEntry entry in filtered)
        {
            HomeLibraryGridView.Items.Add(BuildLibraryBookCard(entry));
        }

        HomeEmptyLibraryBanner.Visibility = filtered.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private UIElement BuildLibraryBookCard(PdfLibraryEntry entry)
    {
        bool fileExists = File.Exists(entry.FilePath);
        var cardBorder = new Border
        {
            Width = 224,
            Height = 252,
            Margin = new Thickness(0, 0, 14, 14),
            CornerRadius = new CornerRadius(10),
            Background = CardBgProxy.Background,
            BorderBrush = CardBgProxy.BorderBrush,
            BorderThickness = new Thickness(1),
            Opacity = fileExists ? 1.0 : 0.6
        };
        cardBorder.Shadow = new ThemeShadow();

        var rootGrid = new Grid();
        rootGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(160) });
        rootGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

        // Top preview area with cover thumbnail + Indexed badge + Pin/Remove buttons
        var previewGrid = new Grid
        {
            Background = new SolidColorBrush(Color.FromArgb(24, 128, 128, 128)),
            CornerRadius = new CornerRadius(9, 9, 0, 0)
        };

        CachedCoverBitmap? cover = PdfLibraryIndexService.Shared.LoadCoverThumbnail(entry.Key);
        if (cover is not null)
        {
            var wb = new WriteableBitmap(cover.Width, cover.Height);
            using (Stream s = wb.PixelBuffer.AsStream())
            {
                s.Write(cover.BgraPixels, 0, cover.BgraPixels.Length);
            }
            wb.Invalidate();
            previewGrid.Children.Add(new Image
            {
                Source = wb,
                Stretch = Stretch.Uniform,
                Margin = new Thickness(8, 8, 8, 4)
            });
        }
        else
        {
            previewGrid.Children.Add(new FontIcon
            {
                Glyph = "\uEA90",
                FontSize = 40,
                Opacity = 0.45,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            });
        }

        // Top-left Indexed / Cache badge
        var badge = new Border
        {
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new Thickness(8, 8, 0, 0),
            Padding = new Thickness(7, 2, 7, 2),
            CornerRadius = new CornerRadius(10),
            Background = new SolidColorBrush(entry.IsIndexed
                ? Color.FromArgb(220, 16, 124, 16)
                : Color.FromArgb(190, 96, 96, 96)),
            Child = new TextBlock
            {
                Text = entry.IsIndexed ? "Indexed" : "Not cached",
                FontSize = 10,
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                Foreground = new SolidColorBrush(Colors.White)
            }
        };
        previewGrid.Children.Add(badge);

        // Top-right Pin + Remove action buttons
        var actionsRow = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 4,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new Thickness(0, 6, 6, 0)
        };

        var pinBtn = new Button
        {
            Width = 26,
            Height = 26,
            MinWidth = 26,
            MinHeight = 26,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(13),
            Background = new SolidColorBrush(entry.IsPinned ? Color.FromArgb(220, 0, 120, 212) : Color.FromArgb(170, 32, 32, 36)),
            BorderThickness = new Thickness(0),
            Content = new FontIcon
            {
                Glyph = "\uE718",
                FontSize = 11,
                Foreground = new SolidColorBrush(Colors.White)
            }
        };
        ToolTipService.SetToolTip(pinBtn, entry.IsPinned ? "Unpin from top" : "Pin to top");
        pinBtn.Click += (_, _) =>
        {
            PdfLibraryIndexService.Shared.TogglePin(entry.Key);
            RefreshHomeLibraryUi();
        };

        var removeBtn = new Button
        {
            Width = 26,
            Height = 26,
            MinWidth = 26,
            MinHeight = 26,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(13),
            Background = new SolidColorBrush(Color.FromArgb(170, 32, 32, 36)),
            BorderThickness = new Thickness(0),
            Content = new FontIcon
            {
                Glyph = "\uE711",
                FontSize = 10,
                Foreground = new SolidColorBrush(Colors.White)
            }
        };
        ToolTipService.SetToolTip(removeBtn, "Remove from Home & delete cache");
        removeBtn.Click += (_, _) =>
        {
            PdfLibraryIndexService.Shared.RemoveEntryAndCache(entry.Key);
            RefreshHomeLibraryUi();
        };

        actionsRow.Children.Add(pinBtn);
        actionsRow.Children.Add(removeBtn);
        previewGrid.Children.Add(actionsRow);

        // Clickable card body to open the PDF immediately using its cache
        var openArea = new Button
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Center,
            Background = new SolidColorBrush(Colors.Transparent),
            BorderThickness = new Thickness(0),
            Padding = new Thickness(10, 6, 10, 8),
            CornerRadius = new CornerRadius(0, 0, 9, 9)
        };
        ToolTipService.SetToolTip(openArea, fileExists ? entry.FilePath : $"File not found: {entry.FilePath}");

        var metaStack = new StackPanel { Spacing = 3 };
        metaStack.Children.Add(new TextBlock
        {
            Text = entry.FileName,
            FontSize = 13,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 2,
            TextWrapping = TextWrapping.Wrap
        });

        string pageMeta = entry.PageCount > 0
            ? $"{entry.PageCount} pages · {FormatBytes(entry.FileSizeBytes)}"
            : FormatBytes(entry.FileSizeBytes);
        metaStack.Children.Add(new TextBlock
        {
            Text = fileExists ? $"{pageMeta} · p.{entry.LastReadPage}" : "File moved or deleted",
            FontSize = 11,
            Opacity = 0.72,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        openArea.Content = metaStack;

        void OpenThisBook()
        {
            if (File.Exists(entry.FilePath))
            {
                OpenSpecificFileRequested?.Invoke(this, entry.FilePath);
            }
        }

        openArea.Click += (_, _) => OpenThisBook();
        previewGrid.Tapped += (_, e) =>
        {
            // Ignore clicks that originated on Pin or Remove buttons
            if (e.OriginalSource is DependencyObject dep)
            {
                DependencyObject? c = dep;
                while (c is not null && !ReferenceEquals(c, previewGrid))
                {
                    if (c is Button) return;
                    c = VisualTreeHelper.GetParent(c);
                }
            }
            OpenThisBook();
        };

        Grid.SetRow(previewGrid, 0);
        Grid.SetRow(openArea, 1);
        rootGrid.Children.Add(previewGrid);
        rootGrid.Children.Add(openArea);
        cardBorder.Child = rootGrid;
        return cardBorder;
    }

    private static string FormatBytes(long bytes)
    {
        if (bytes < 1024) return $"{bytes} B";
        if (bytes < 1024 * 1024) return $"{bytes / 1024.0:0.#} KB";
        return $"{bytes / (1024.0 * 1024.0):0.#} MB";
    }

    private void OnThumbnailSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ThumbnailsList.SelectedItem is int pageIdx)
        {
            ViewModel.GoToPageCommand.Execute(pageIdx + 1);
        }
    }

    private async void OnThumbnailContainerChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.InRecycleQueue || args.Item is not int pageIdx || ViewModel.RenderCache is null)
        {
            return;
        }

        if (args.ItemContainer.ContentTemplateRoot is StackPanel stack &&
            stack.Children[0] is Border border &&
            border.Child is Image thumbImage &&
            stack.Children[1] is TextBlock label)
        {
            label.Text = $"Page {pageIdx + 1}";
            thumbImage.Source = null;

            try
            {
                RenderedPageBuffer buf = await ViewModel.RenderCache.GetOrRenderPageAsync(
                    pageIdx,
                    0.28,
                    ViewModel.UserRotationDeltaDegrees,
                    ViewModel.DarkModePageInversion,
                    ViewModel.DocumentRevision,
                    PdfWorkPriority.Low);

                var wb = new WriteableBitmap(buf.PixelWidth, buf.PixelHeight);
                using (Stream s = wb.PixelBuffer.AsStream())
                {
                    s.Write(buf.BgraPixels, 0, buf.BgraPixels.Length);
                }
                wb.Invalidate();
                thumbImage.Source = wb;
            }
            catch
            {
                // Ignore cancelled/recycled thumbnail requests
            }
        }
    }

    private void OnSearchBoxKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            bool shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            if (shift)
            {
                ViewModel.PreviousSearchMatchCommand.Execute(null);
            }
            else
            {
                ViewModel.NextSearchMatchCommand.Execute(null);
            }
            e.Handled = true;
        }
        else if (e.Key == VirtualKey.Escape)
        {
            ViewModel.CloseSearchCommand.Execute(null);
            e.Handled = true;
        }
    }

    private void OnTogglePinToolbarClick(object sender, RoutedEventArgs e) =>
        PinToolbarChangedRequested?.Invoke(this, PinToolbarMenuItem.IsChecked);

    private void OnToggleFullscreenClick(object sender, RoutedEventArgs e) =>
        ToggleFullscreenRequested?.Invoke(this, EventArgs.Empty);

    private void OnAppThemeClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string tag } && Enum.TryParse<AppThemeMode>(tag, out var mode))
        {
            AppThemeChangeRequested?.Invoke(this, mode);
        }
    }

    private void OnAccelOpen(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.OpenFileCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelNewTab(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        NewTabRequested?.Invoke(this, EventArgs.Empty);
        args.Handled = true;
    }

    private void OnAccelCloseTab(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        CloseTabRequested?.Invoke(this, EventArgs.Empty);
        args.Handled = true;
    }

    private void OnAccelSave(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.SaveCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelSaveAs(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.SaveAsCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelPrint(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.PrintCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelFind(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.OpenSearchCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelUndo(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (FocusManager.GetFocusedElement(XamlRoot) is TextBox)
        {
            return;
        }
        ViewModel.UndoCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelRedo(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (FocusManager.GetFocusedElement(XamlRoot) is TextBox)
        {
            return;
        }
        ViewModel.RedoCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelPaste(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (FocusManager.GetFocusedElement(XamlRoot) is TextBox)
        {
            return;
        }

        if (ViewModel.CanAnnotate)
        {
            args.Handled = true;
            _ = PasteImageFromClipboardAsync();
        }
    }

    private void OnAccelZoomIn(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.ZoomInCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelZoomOut(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.ZoomOutCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelResetZoom(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.ResetZoomCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelCaretBrowsing(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.ToggleCaretBrowsingCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelFullScreen(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ToggleFullscreenRequested?.Invoke(this, EventArgs.Empty);
        args.Handled = true;
    }

    private void OnAccelReadAloud(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ViewModel.ToggleReadAloudCommand.Execute(null);
        args.Handled = true;
    }

    private void OnAccelEscape(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (ViewModel.IsSearchOpen)
        {
            ViewModel.CloseSearchCommand.Execute(null);
            args.Handled = true;
        }
        else if (ViewModel.ActiveTool != PdfAnnotationTool.Cursor)
        {
            ViewModel.ActiveTool = PdfAnnotationTool.Cursor;
            args.Handled = true;
        }
        else if (_isFullScreen)
        {
            ToggleFullscreenRequested?.Invoke(this, EventArgs.Empty);
            args.Handled = true;
        }
    }
}
