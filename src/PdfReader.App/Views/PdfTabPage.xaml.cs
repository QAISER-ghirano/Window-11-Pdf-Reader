using Microsoft.UI;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using PdfReader.App.Services;
using PdfReader.App.ViewModels;
using PdfReader.App.Views.Controls;
using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using PdfReader.Core.Services;
using System.ComponentModel;
using System.Runtime.InteropServices.WindowsRuntime;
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
        };
        ActualThemeChanged += (_, _) => SetToolbarAutoHideState(_isFullScreen, _isToolbarPinned);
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
            if (e.PropertyName is nameof(PdfTabViewModel.ActiveTool) or nameof(PdfTabViewModel.HasDocument))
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
        EraseToolButton.IsChecked = tool == PdfAnnotationTool.Erase;
        AddTextToolButton.IsChecked = tool == PdfAnnotationTool.AddText;
        AddNoteToolButton.IsChecked = tool == PdfAnnotationTool.AddNote;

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
            PdfAnnotationTool.Highlight => "Highlight — drag over text or an area to highlight (Esc to finish)",
            PdfAnnotationTool.AddText => "Add text — click anywhere on a page to place a text box (Esc to finish)",
            PdfAnnotationTool.Draw => "Draw — drag to ink on the page (Esc to finish)",
            PdfAnnotationTool.Erase => "Erase — click or drag over highlights, ink, or text boxes",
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
        if (args.InvokedItem is BookmarkItem bm && bm.TargetPageIndex is { } pageIdx)
        {
            ViewModel.GoToPageCommand.Execute(pageIdx + 1);
        }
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
