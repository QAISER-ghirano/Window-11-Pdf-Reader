using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using PdfReader.Core.Services;
using System.Collections.ObjectModel;

namespace PdfReader.App.ViewModels;

public enum NavigationPaneSection
{
    Bookmarks = 0,
    Thumbnails = 1,
    Signatures = 2
}

public sealed partial class PdfTabViewModel : ObservableObject, IDisposable
{
    private PdfDocumentSession? _session;
    private PageRenderCache? _renderCache;
    private readonly UndoRedoManager _undoRedo = new();
    private readonly Dictionary<int, List<PdfAnnotationModel>> _pageAnnotations = new();
    private readonly HashSet<int> _loadedAnnotationPages = new();
    private readonly Dictionary<int, List<PdfFormFieldModel>> _pageFormFields = new();
    private CancellationTokenSource? _searchCts;
    private CancellationTokenSource? _indexCts;
    private PdfDocumentIndex? _activeDocumentIndex;
    private bool _disposed;

    public Guid TabId { get; } = Guid.NewGuid();

    public UndoRedoManager UndoRedo => _undoRedo;
    public ReadAloudViewModel ReadAloud { get; } = new();

    public PdfDocumentSession? Session => _session;
    public PageRenderCache? RenderCache => _renderCache;

    [ObservableProperty]
    private string? _filePath;

    [ObservableProperty]
    private string _documentTitle = "Home";

    [ObservableProperty]
    private bool _hasDocument;

    [ObservableProperty]
    private bool _isLoading;

    [ObservableProperty]
    private bool _isIndexing;

    [ObservableProperty]
    private string _indexingStatusText = string.Empty;

    [ObservableProperty]
    private bool _wasLoadedFromCache;

    [ObservableProperty]
    private string? _errorMessage;

    [ObservableProperty]
    private bool _hasUnsavedChanges;

    [ObservableProperty]
    private int _currentPage = 1;

    [ObservableProperty]
    private int _totalPages;

    [ObservableProperty]
    private PageViewMode _viewMode = PageViewMode.SinglePage;

    [ObservableProperty]
    private ZoomMode _zoomMode = ZoomMode.FitToWidth;

    [ObservableProperty]
    private double _zoomFactor = 1.0;

    [ObservableProperty]
    private int _userRotationDeltaDegrees;

    [ObservableProperty]
    private bool _persistRotationOnSave = true;

    [ObservableProperty]
    private bool _darkModePageInversion;

    [ObservableProperty]
    private bool _isPaneOpen;

    [ObservableProperty]
    private NavigationPaneSection _selectedPaneSection = NavigationPaneSection.Bookmarks;

    [ObservableProperty]
    private bool _isSearchOpen;

    [ObservableProperty]
    private string _searchQuery = string.Empty;

    [ObservableProperty]
    private bool _matchCase;

    [ObservableProperty]
    private int _activeMatchIndex = -1;

    [ObservableProperty]
    private bool _isCaretBrowsingEnabled;

    [ObservableProperty]
    private bool _isCaretTeachingTipOpen;

    [ObservableProperty]
    private PdfAnnotationTool _activeTool = PdfAnnotationTool.Cursor;

    [ObservableProperty]
    private PdfAnnotationColor _highlightColor = PdfAnnotationColor.Yellow;

    [ObservableProperty]
    private double _highlightOpacity = 0.45;

    [ObservableProperty]
    private int _selectedHighlighterPresetIndex;

    [ObservableProperty]
    private bool _isFreehandHighlighter;

    [ObservableProperty]
    private double _freehandHighlighterWidth = 16.0;

    [ObservableProperty]
    private PdfAnnotationColor _inkColor = PdfAnnotationColor.InkBlue;

    [ObservableProperty]
    private double _inkStrokeWidth = 2.0;

    [ObservableProperty]
    private double _inkOpacity = 1.0;

    [ObservableProperty]
    private int _selectedPenPresetIndex;

    [ObservableProperty]
    private PdfShapeKind _activeShapeKind = PdfShapeKind.Rectangle;

    [ObservableProperty]
    private PdfAnnotationColor _shapeStrokeColor = PdfAnnotationColor.InkRed;

    [ObservableProperty]
    private bool _shapeUseFill;

    [ObservableProperty]
    private double _shapeStrokeWidth = 2.5;

    [ObservableProperty]
    private double _shapeOpacity = 1.0;

    public List<PenPreset> PenPresets { get; } = new()
    {
        new PenPreset { Name = "Fine Pen", Color = PdfAnnotationColor.InkBlue, StrokeWidth = 2.0, Opacity = 1.0 },
        new PenPreset { Name = "Medium Pen", Color = PdfAnnotationColor.InkBlack, StrokeWidth = 4.0, Opacity = 1.0 },
        new PenPreset { Name = "Bold Marker", Color = PdfAnnotationColor.InkRed, StrokeWidth = 8.0, Opacity = 0.85 }
    };

    public List<HighlighterPreset> HighlighterPresets { get; } = new()
    {
        new HighlighterPreset { Name = "Yellow", Color = PdfAnnotationColor.Yellow, Opacity = 0.45, IsFreehand = false, FreehandWidth = 16.0 },
        new HighlighterPreset { Name = "Green", Color = PdfAnnotationColor.Green, Opacity = 0.45, IsFreehand = false, FreehandWidth = 16.0 },
        new HighlighterPreset { Name = "Pink Marker", Color = PdfAnnotationColor.Pink, Opacity = 0.45, IsFreehand = true, FreehandWidth = 18.0 }
    };

    public bool IsShapeToolActive =>
        ActiveTool is PdfAnnotationTool.ShapeRectangle or PdfAnnotationTool.ShapeEllipse or PdfAnnotationTool.ShapeArrow;

    [ObservableProperty]
    private double _freeTextFontSize = 14.0;

    [ObservableProperty]
    private PdfAnnotationColor _freeTextColor = PdfAnnotationColor.InkBlack;

    [ObservableProperty]
    private double _freeTextLineSpacing = 1.25;

    [ObservableProperty]
    private DocumentPermissions _permissions = DocumentPermissions.Unrestricted;

    [ObservableProperty]
    private int _documentRevision;

    [ObservableProperty]
    private bool _canUndo;

    [ObservableProperty]
    private bool _canRedo;

    [ObservableProperty]
    private CaretPosition? _activeCaret;

    public ObservableCollection<BookmarkItem> Bookmarks { get; } = new();
    public ObservableCollection<int> PageIndices { get; } = new();
    public ObservableCollection<SearchMatch> SearchMatches { get; } = new();
    public ObservableCollection<DigitalSignatureInfo> Signatures { get; } = new();

    public string TabHeaderText => HasUnsavedChanges ? $"{DocumentTitle} •" : DocumentTitle;
    public string ZoomPercentText => $"{Math.Round(ZoomFactor * 100)}%";
    public bool HasBookmarks => Bookmarks.Count > 0;
    public bool HasSignatures => Signatures.Count > 0;

    public string SearchCountText =>
        SearchMatches.Count == 0
            ? (string.IsNullOrWhiteSpace(SearchQuery) ? string.Empty : "0 / 0")
            : $"{ActiveMatchIndex + 1} / {SearchMatches.Count}";

    public string SignatureBadgeSummary
    {
        get
        {
            if (Signatures.Count == 0)
            {
                return "Unsigned";
            }

            if (Signatures.Any(s => s.Status == SignatureVerificationStatus.InvalidTampered))
            {
                return "Invalid signature";
            }

            if (Signatures.All(s => s.Status == SignatureVerificationStatus.Valid))
            {
                return Signatures.Count == 1 ? "Signed (Valid)" : $"{Signatures.Count} Signatures (Valid)";
            }

            return $"{Signatures.Count} Signature(s)";
        }
    }

    public bool CanAnnotate => HasDocument && Permissions.CanAnnotate;
    public bool CanFillForms => HasDocument && Permissions.CanFillForms;
    public bool CanPrint => HasDocument && Permissions.CanPrint;
    public bool CanCopyText => HasDocument && Permissions.CanCopyText;

    public event EventHandler<int>? ScrollToPageRequested;
    public event EventHandler<SearchMatch>? NavigateToSearchMatchRequested;
    public event EventHandler? ViewportRefreshRequested;
    public event EventHandler<int>? PageOverlayChanged;
    public event EventHandler<int>? PageRenderInvalidated;
    public event EventHandler? PasteImageRequested;
    public event EventHandler? OpenFileRequested;
    public event EventHandler? SaveRequested;
    public event EventHandler? SaveAsRequested;
    public event EventHandler? PrintRequested;
    public event EventHandler? ReadAloudRequested;
    public event EventHandler? SignatureDialogRequested;
    public event EventHandler? FocusSearchBoxRequested;

    public PdfTabViewModel()
    {
        _undoRedo.StateChanged += (_, _) =>
        {
            CanUndo = _undoRedo.CanUndo;
            CanRedo = _undoRedo.CanRedo;
        };
    }

    partial void OnActiveToolChanged(PdfAnnotationTool value) => OnPropertyChanged(nameof(IsShapeToolActive));

    partial void OnInkColorChanged(PdfAnnotationColor value)
    {
        if (SelectedPenPresetIndex >= 0 && SelectedPenPresetIndex < PenPresets.Count)
        {
            PenPresets[SelectedPenPresetIndex].Color = value;
        }
    }

    partial void OnInkStrokeWidthChanged(double value)
    {
        if (SelectedPenPresetIndex >= 0 && SelectedPenPresetIndex < PenPresets.Count)
        {
            PenPresets[SelectedPenPresetIndex].StrokeWidth = value;
        }
    }

    partial void OnInkOpacityChanged(double value)
    {
        if (SelectedPenPresetIndex >= 0 && SelectedPenPresetIndex < PenPresets.Count)
        {
            PenPresets[SelectedPenPresetIndex].Opacity = value;
        }
    }

    partial void OnHighlightColorChanged(PdfAnnotationColor value)
    {
        if (SelectedHighlighterPresetIndex >= 0 && SelectedHighlighterPresetIndex < HighlighterPresets.Count)
        {
            HighlighterPresets[SelectedHighlighterPresetIndex].Color = value;
        }
    }

    partial void OnHighlightOpacityChanged(double value)
    {
        if (SelectedHighlighterPresetIndex >= 0 && SelectedHighlighterPresetIndex < HighlighterPresets.Count)
        {
            HighlighterPresets[SelectedHighlighterPresetIndex].Opacity = value;
        }
    }

    partial void OnIsFreehandHighlighterChanged(bool value)
    {
        if (SelectedHighlighterPresetIndex >= 0 && SelectedHighlighterPresetIndex < HighlighterPresets.Count)
        {
            HighlighterPresets[SelectedHighlighterPresetIndex].IsFreehand = value;
        }
    }

    partial void OnFreehandHighlighterWidthChanged(double value)
    {
        if (SelectedHighlighterPresetIndex >= 0 && SelectedHighlighterPresetIndex < HighlighterPresets.Count)
        {
            HighlighterPresets[SelectedHighlighterPresetIndex].FreehandWidth = value;
        }
    }

    public void SelectPenPreset(int index, bool activateTool = true)
    {
        if (index < 0 || index >= PenPresets.Count)
        {
            return;
        }

        SelectedPenPresetIndex = index;
        PenPreset preset = PenPresets[index];
        InkColor = preset.Color;
        InkStrokeWidth = preset.StrokeWidth;
        InkOpacity = preset.Opacity;
        if (activateTool)
        {
            ActiveTool = PdfAnnotationTool.Draw;
        }
    }

    public void SelectHighlighterPreset(int index, bool activateTool = true)
    {
        if (index < 0 || index >= HighlighterPresets.Count)
        {
            return;
        }

        SelectedHighlighterPresetIndex = index;
        HighlighterPreset preset = HighlighterPresets[index];
        HighlightColor = preset.Color;
        HighlightOpacity = preset.Opacity;
        IsFreehandHighlighter = preset.IsFreehand;
        FreehandHighlighterWidth = preset.FreehandWidth;
        if (activateTool)
        {
            ActiveTool = PdfAnnotationTool.Highlight;
        }
    }

    public void SelectShape(PdfShapeKind kind, bool activateTool = true)
    {
        ActiveShapeKind = kind;
        if (activateTool)
        {
            ActiveTool = kind switch
            {
                PdfShapeKind.Ellipse => PdfAnnotationTool.ShapeEllipse,
                PdfShapeKind.Arrow => PdfAnnotationTool.ShapeArrow,
                _ => PdfAnnotationTool.ShapeRectangle
            };
        }
    }

    public PdfAnnotationTool ActiveShapeTool => ActiveShapeKind switch
    {
        PdfShapeKind.Ellipse => PdfAnnotationTool.ShapeEllipse,
        PdfShapeKind.Arrow => PdfAnnotationTool.ShapeArrow,
        _ => PdfAnnotationTool.ShapeRectangle
    };

    partial void OnDocumentTitleChanged(string value) => OnPropertyChanged(nameof(TabHeaderText));
    partial void OnHasUnsavedChangesChanged(bool value) => OnPropertyChanged(nameof(TabHeaderText));
    partial void OnCurrentPageChanged(int value)
    {
        if (HasDocument && !string.IsNullOrWhiteSpace(FilePath) && value >= 1)
        {
            PdfLibraryIndexService.Shared.UpdateLastReadPage(FilePath, value);
        }
    }
    partial void OnZoomFactorChanged(double value) => OnPropertyChanged(nameof(ZoomPercentText));
    partial void OnActiveMatchIndexChanged(int value) => OnPropertyChanged(nameof(SearchCountText));
    partial void OnSearchQueryChanged(string value)
    {
        OnPropertyChanged(nameof(SearchCountText));
        _ = RunSearchAsync();
    }
    partial void OnMatchCaseChanged(bool value) => _ = RunSearchAsync();

    partial void OnUserRotationDeltaDegreesChanged(int value)
    {
        if (PersistRotationOnSave && HasDocument)
        {
            HasUnsavedChanges = true;
        }
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    partial void OnDarkModePageInversionChanged(bool value) =>
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);

    partial void OnViewModeChanged(PageViewMode value) =>
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);

    partial void OnIsCaretBrowsingEnabledChanged(bool value)
    {
        if (value)
        {
            IsCaretTeachingTipOpen = true;
            if (HasDocument && ActiveCaret is null)
            {
                ActiveCaret = new CaretPosition(Math.Clamp(CurrentPage - 1, 0, Math.Max(0, TotalPages - 1)), 0, default);
            }
        }
        else
        {
            ActiveCaret = null;
        }
        PageOverlayChanged?.Invoke(this, Math.Clamp(CurrentPage - 1, 0, Math.Max(0, TotalPages - 1)));
    }

    public async Task LoadDocumentAsync(
        string filePath,
        Func<bool, Task<string?>> passwordPromptCallback,
        CancellationToken cancellationToken = default)
    {
        IsLoading = true;
        ErrorMessage = null;

        try
        {
            PdfDocumentIndex? cachedIndex = PdfLibraryIndexService.Shared.TryLoadValidIndex(filePath);
            byte[] fileBytes = await PdfLibraryIndexService.Shared.ReadFileBytesCachedAsync(filePath, cancellationToken);
            PdfDocumentSession? session = null;
            string? password = null;
            bool isRetry = false;

            while (session is null)
            {
                try
                {
                    session = await PdfDocumentSession.OpenAsync(fileBytes, filePath, password, cancellationToken, cachedIndex);
                }
                catch (PdfPasswordRequiredException)
                {
                    password = await passwordPromptCallback(isRetry);
                    if (password is null)
                    {
                        if (!HasDocument)
                        {
                            ErrorMessage = "Opening cancelled because a password is required.";
                        }
                        return;
                    }
                    isRetry = true;
                }
            }

            UnloadCurrentSession();

            _session = session;
            _renderCache = new PageRenderCache(session);
            _activeDocumentIndex = cachedIndex;
            WasLoadedFromCache = cachedIndex is not null;
            FilePath = filePath;
            DocumentTitle = Path.GetFileName(filePath);
            TotalPages = session.PageCount;
            CurrentPage = 1;
            UserRotationDeltaDegrees = 0;
            HasUnsavedChanges = false;
            HasDocument = true;
            Permissions = session.Permissions;
            _undoRedo.Clear();

            // Pre-seed page 0 rendered bitmap from warm cache if available for instant paint
            int nextRev = DocumentRevision + 1;
            if (!DarkModePageInversion &&
                PdfLibraryIndexService.Shared.TryLoadWarmRenderedPage(filePath, 0) is { } warmPage)
            {
                _renderCache.SeedPage(
                    new PageCacheKey(0, warmPage.ZoomBucket, 0, false, nextRev),
                    warmPage.Buffer);
            }

            PdfLibraryIndexService.Shared.RecordDocumentOpened(filePath, session.PageCount, cachedIndex);

            Bookmarks.Clear();
            List<BookmarkItem>? customToc = PdfLibraryIndexService.Shared.TryLoadCustomBookmarks(filePath);
            IEnumerable<BookmarkItem> initialBookmarks = customToc ?? (IEnumerable<BookmarkItem>)session.Bookmarks;
            foreach (BookmarkItem bm in initialBookmarks)
            {
                Bookmarks.Add(bm);
            }
            OnPropertyChanged(nameof(HasBookmarks));

            PageIndices.Clear();
            for (int i = 0; i < session.PageCount; i++)
            {
                PageIndices.Add(i);
            }

            IReadOnlyList<DigitalSignatureInfo> sigs = await PdfSignatureVerifier.VerifyDocumentSignaturesAsync(session, cancellationToken);
            Signatures.Clear();
            foreach (DigitalSignatureInfo sig in sigs)
            {
                Signatures.Add(sig);
            }
            OnPropertyChanged(nameof(HasSignatures));
            OnPropertyChanged(nameof(SignatureBadgeSummary));
            OnPropertyChanged(nameof(CanAnnotate));
            OnPropertyChanged(nameof(CanFillForms));
            OnPropertyChanged(nameof(CanPrint));
            OnPropertyChanged(nameof(CanCopyText));

            DocumentRevision++;
            ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);

            if (cachedIndex is null)
            {
                StartBackgroundIndexing(session, filePath);
            }
            else
            {
                IsIndexing = false;
                IndexingStatusText = $"Opened from index cache ({session.PageCount} pages)";
                _ = ClearIndexingStatusLaterAsync(IndexingStatusText);
            }
        }
        catch (OperationCanceledException)
        {
            // Cancelled open
        }
        catch (Exception ex)
        {
            ErrorMessage = ex.Message;
        }
        finally
        {
            IsLoading = false;
        }
    }

    public async Task<List<PdfAnnotationModel>> GetPageAnnotationsAsync(int pageIndex, CancellationToken ct = default)
    {
        if (_session is null)
        {
            return new List<PdfAnnotationModel>();
        }

        if (!_loadedAnnotationPages.Contains(pageIndex))
        {
            List<PdfAnnotationModel> loaded = await _session.GetAnnotationsAsync(pageIndex, ct);
            _loadedAnnotationPages.Add(pageIndex);

            if (_pageAnnotations.TryGetValue(pageIndex, out List<PdfAnnotationModel>? existing))
            {
                loaded.AddRange(existing);
                _pageAnnotations[pageIndex] = loaded;
            }
            else
            {
                _pageAnnotations[pageIndex] = loaded;
            }
        }

        return _pageAnnotations[pageIndex].Where(a => !a.IsDeleted).ToList();
    }

    public async Task<List<PdfFormFieldModel>> GetPageFormFieldsAsync(int pageIndex, CancellationToken ct = default)
    {
        if (_session is null)
        {
            return new List<PdfFormFieldModel>();
        }

        if (!_pageFormFields.TryGetValue(pageIndex, out List<PdfFormFieldModel>? list))
        {
            list = await _session.GetFormFieldsAsync(pageIndex, ct);
            _pageFormFields[pageIndex] = list;
        }

        return list;
    }

    public void AddAnnotationWithUndo(PdfAnnotationModel annotation)
    {
        if (!CanAnnotate)
        {
            return;
        }

        int pageIdx = annotation.PageIndex;
        if (!_pageAnnotations.TryGetValue(pageIdx, out List<PdfAnnotationModel>? list))
        {
            list = new List<PdfAnnotationModel>();
            _pageAnnotations[pageIdx] = list;
        }

        var action = new DelegateUndoAction(
            $"Add {annotation.GetType().Name.Replace("AnnotationModel", string.Empty)}",
            () =>
            {
                annotation.IsDeleted = false;
                if (!list.Contains(annotation))
                {
                    list.Add(annotation);
                }
                MarkDirtyAndNotifyPage(pageIdx);
            },
            () =>
            {
                annotation.IsDeleted = true;
                MarkDirtyAndNotifyPage(pageIdx);
            });

        _undoRedo.RecordAndExecute(action);
    }

    public void DeleteAnnotationWithUndo(PdfAnnotationModel annotation)
    {
        if (!CanAnnotate || annotation.IsDeleted)
        {
            return;
        }

        int pageIdx = annotation.PageIndex;
        var action = new DelegateUndoAction(
            "Erase annotation",
            () =>
            {
                annotation.IsDeleted = true;
                if (annotation.NativeAnnotIndex >= 0)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                MarkDirtyAndNotifyPage(pageIdx);
            },
            () =>
            {
                annotation.IsDeleted = false;
                if (annotation.NativeAnnotIndex >= 0)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                MarkDirtyAndNotifyPage(pageIdx);
            });

        _undoRedo.RecordAndExecute(action);
    }

    /// <summary>
    /// Hides the baked PDFium copy of a saved annotation immediately when the user starts
    /// moving, resizing, or editing it, so there is never a duplicate ghost underneath.
    /// </summary>
    public void HideSavedAnnotationLive(PdfAnnotationModel annotation)
    {
        if (annotation.NativeAnnotIndex < 0)
        {
            return;
        }

        if (!annotation.IsModified)
        {
            annotation.IsModified = true;
            SyncHiddenNativeAnnotationsForPage(annotation.PageIndex);
        }
    }

    public void SyncHiddenNativeAnnotationsForPage(int pageIdx)
    {
        if (_session is null)
        {
            return;
        }

        IEnumerable<int> hidden = _pageAnnotations.TryGetValue(pageIdx, out List<PdfAnnotationModel>? list)
            ? list.Where(a => a.NativeAnnotIndex >= 0 && (a.IsDeleted || a.IsModified)).Select(a => a.NativeAnnotIndex)
            : Array.Empty<int>();

        _session.SetHiddenNativeAnnotations(pageIdx, hidden);
        _renderCache?.InvalidatePage(pageIdx);
        PageRenderInvalidated?.Invoke(this, pageIdx);
    }

    public void UpdateShapeWithUndo(
        ShapeAnnotationModel model,
        PdfPoint oldStart,
        PdfPoint oldEnd,
        PdfPoint newStart,
        PdfPoint newEnd,
        bool notifyOnInitialExecute = true)
    {
        if (!CanAnnotate)
        {
            return;
        }

        if (Math.Abs(oldStart.X - newStart.X) < 0.05 &&
            Math.Abs(oldStart.Y - newStart.Y) < 0.05 &&
            Math.Abs(oldEnd.X - newEnd.X) < 0.05 &&
            Math.Abs(oldEnd.Y - newEnd.Y) < 0.05)
        {
            return;
        }

        int pageIdx = model.PageIndex;
        bool isInitialExecute = true;
        var action = new DelegateUndoAction(
            "Move or resize shape",
            () =>
            {
                model.StartPoint = newStart;
                model.EndPoint = newEnd;
                bool wasModified = model.IsModified;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0 && !wasModified)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }

                if (isInitialExecute && !notifyOnInitialExecute)
                {
                    isInitialExecute = false;
                    HasUnsavedChanges = true;
                }
                else
                {
                    isInitialExecute = false;
                    MarkDirtyAndNotifyPage(pageIdx);
                }
            },
            () =>
            {
                model.StartPoint = oldStart;
                model.EndPoint = oldEnd;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                MarkDirtyAndNotifyPage(pageIdx);
            });

        _undoRedo.RecordAndExecute(action);
    }

    public void UpdateImageWithUndo(
        ImageAnnotationModel model,
        PdfRect oldBounds,
        PdfRect newBounds,
        bool notifyOnInitialExecute = false)
    {
        if (!CanAnnotate)
        {
            return;
        }

        if (oldBounds == newBounds)
        {
            return;
        }

        int pageIdx = model.PageIndex;
        bool isInitialExecute = true;
        var action = new DelegateUndoAction(
            "Move or resize image",
            () =>
            {
                model.Bounds = newBounds;
                bool wasModified = model.IsModified;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0 && !wasModified)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }

                if (isInitialExecute && !notifyOnInitialExecute)
                {
                    isInitialExecute = false;
                    HasUnsavedChanges = true;
                }
                else
                {
                    isInitialExecute = false;
                    MarkDirtyAndNotifyPage(pageIdx);
                }
            },
            () =>
            {
                model.Bounds = oldBounds;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                MarkDirtyAndNotifyPage(pageIdx);
            });

        _undoRedo.RecordAndExecute(action);
    }

    public void UpdateFreeTextWithUndo(FreeTextAnnotationModel model, PdfRect oldBounds, PdfRect newBounds, string oldText, string newText) =>
        RecordFreeTextEditWithUndo(model, oldBounds, newBounds, oldText, newText, notifyOnInitialExecute: true);

    public void RecordFreeTextEditWithUndo(
        FreeTextAnnotationModel model,
        PdfRect oldBounds,
        PdfRect newBounds,
        string oldText,
        string newText,
        bool notifyOnInitialExecute = false)
    {
        if (!CanAnnotate)
        {
            return;
        }

        if (oldBounds == newBounds && oldText == newText)
        {
            return;
        }

        int pageIdx = model.PageIndex;
        bool isInitialExecute = true;
        var action = new DelegateUndoAction(
            "Edit text box",
            () =>
            {
                model.Bounds = newBounds;
                model.Text = newText;
                bool wasModified = model.IsModified;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0 && !wasModified)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                if (isInitialExecute && !notifyOnInitialExecute)
                {
                    isInitialExecute = false;
                    HasUnsavedChanges = true;
                }
                else
                {
                    isInitialExecute = false;
                    MarkDirtyAndNotifyPage(pageIdx);
                }
            },
            () =>
            {
                model.Bounds = oldBounds;
                model.Text = oldText;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                MarkDirtyAndNotifyPage(pageIdx);
            });

        _undoRedo.RecordAndExecute(action);
    }

    public void UpdateFreeTextStyle(FreeTextAnnotationModel model, double newFontSize, PdfAnnotationColor newColor, double newLineSpacing)
    {
        if (!CanAnnotate)
        {
            return;
        }

        double oldFontSize = model.FontSize;
        PdfAnnotationColor oldColor = model.TextColor;
        double oldSpacing = model.LineSpacing;
        if (Math.Abs(oldFontSize - newFontSize) < 0.01 &&
            oldColor == newColor &&
            Math.Abs(oldSpacing - newLineSpacing) < 0.01)
        {
            return;
        }

        int pageIdx = model.PageIndex;
        bool isInitialExecute = true;
        var action = new DelegateUndoAction(
            "Style text box",
            () =>
            {
                model.FontSize = newFontSize;
                model.TextColor = newColor;
                model.LineSpacing = newLineSpacing;
                bool wasModified = model.IsModified;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0 && !wasModified)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                if (isInitialExecute)
                {
                    isInitialExecute = false;
                    HasUnsavedChanges = true;
                }
                else
                {
                    MarkDirtyAndNotifyPage(pageIdx);
                }
            },
            () =>
            {
                model.FontSize = oldFontSize;
                model.TextColor = oldColor;
                model.LineSpacing = oldSpacing;
                model.IsModified = true;
                if (model.NativeAnnotIndex >= 0)
                {
                    SyncHiddenNativeAnnotationsForPage(pageIdx);
                }
                MarkDirtyAndNotifyPage(pageIdx);
            });

        _undoRedo.RecordAndExecute(action);
    }

    public void MarkUnsavedWithoutRedraw() => HasUnsavedChanges = true;

    public void RecordFormFieldEdit(PdfFormFieldModel field, string oldValue, bool oldChecked, int oldSelectedIndex, string newValue, bool newChecked, int newSelectedIndex)
    {
        if (!CanFillForms)
        {
            return;
        }

        if (oldValue == newValue && oldChecked == newChecked && oldSelectedIndex == newSelectedIndex)
        {
            return;
        }

        int pageIdx = field.PageIndex;
        var action = new DelegateUndoAction(
            $"Edit {field.AccessibleLabel}",
            () =>
            {
                field.Value = newValue;
                field.IsChecked = newChecked;
                field.SelectedOptionIndex = newSelectedIndex;
                field.IsDirty = true;
                MarkDirtyAndNotifyPage(pageIdx);
            },
            () =>
            {
                field.Value = oldValue;
                field.IsChecked = oldChecked;
                field.SelectedOptionIndex = oldSelectedIndex;
                field.IsDirty = true;
                MarkDirtyAndNotifyPage(pageIdx);
            });

        _undoRedo.RecordAndExecute(action);
    }

    public void MarkDirtyAndNotifyPage(int pageIndex)
    {
        HasUnsavedChanges = true;
        PageOverlayChanged?.Invoke(this, pageIndex);
    }

    public async Task<bool> SaveToPathAsync(string targetPath, CancellationToken ct = default)
    {
        if (_session is null)
        {
            return false;
        }

        IsLoading = true;
        ErrorMessage = null;
        try
        {
            int rotationToPersist = PersistRotationOnSave ? UserRotationDeltaDegrees : 0;
            await PdfAnnotationSerializer.SaveDocumentAsync(
                _session,
                targetPath,
                _pageAnnotations,
                _pageFormFields,
                rotationToPersist,
                ct);

            FilePath = targetPath;
            DocumentTitle = Path.GetFileName(targetPath);
            HasUnsavedChanges = false;
            if (rotationToPersist != 0)
            {
                UserRotationDeltaDegrees = 0;
            }

            // Refresh cached annotations/forms & invalidate rendered pages
            _pageAnnotations.Clear();
            _loadedAnnotationPages.Clear();
            _pageFormFields.Clear();
            _renderCache?.InvalidateAll();
            _undoRedo.Clear();
            DocumentRevision++;
            ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
            PdfLibraryIndexService.Shared.RecordDocumentOpened(targetPath, _session.PageCount);
            StartBackgroundIndexing(_session, targetPath);
            return true;
        }
        catch (Exception ex)
        {
            ErrorMessage = $"Failed to save PDF: {ex.Message}";
            return false;
        }
        finally
        {
            IsLoading = false;
        }
    }

    public async Task RunSearchAsync()
    {
        _searchCts?.Cancel();
        _searchCts?.Dispose();
        _searchCts = null;

        SearchMatches.Clear();
        ActiveMatchIndex = -1;
        OnPropertyChanged(nameof(SearchCountText));

        if (_session is null || string.IsNullOrWhiteSpace(SearchQuery))
        {
            ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
            return;
        }

        var cts = new CancellationTokenSource();
        _searchCts = cts;

        try
        {
            await Task.Delay(140, cts.Token);
            IReadOnlyList<SearchMatch> results = await PdfSearchEngine.SearchAsync(
                _session,
                SearchQuery,
                MatchCase,
                cts.Token,
                _activeDocumentIndex?.PageTexts);

            if (cts.Token.IsCancellationRequested)
            {
                return;
            }

            foreach (SearchMatch match in results)
            {
                SearchMatches.Add(match);
            }

            if (SearchMatches.Count > 0)
            {
                // Pick first match on or after current page
                int firstOnOrAfter = -1;
                for (int i = 0; i < SearchMatches.Count; i++)
                {
                    if (SearchMatches[i].PageIndex >= CurrentPage - 1)
                    {
                        firstOnOrAfter = i;
                        break;
                    }
                }
                ActiveMatchIndex = firstOnOrAfter >= 0 ? firstOnOrAfter : 0;
                NavigateToSearchMatchRequested?.Invoke(this, SearchMatches[ActiveMatchIndex]);
            }

            OnPropertyChanged(nameof(SearchCountText));
            ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
        }
        catch (OperationCanceledException)
        {
            // Superseded by newer search query
        }
    }

    public void SaveBookmarksEdit()
    {
        OnPropertyChanged(nameof(HasBookmarks));
        if (!string.IsNullOrWhiteSpace(FilePath))
        {
            PdfLibraryIndexService.Shared.SaveCustomBookmarks(FilePath, Bookmarks);
        }
    }

    public void AddBookmarkItem(string title, int targetPage1Based, BookmarkItem? parent = null)
    {
        if (!HasDocument || string.IsNullOrWhiteSpace(title))
        {
            return;
        }

        int pageIdx = Math.Clamp(targetPage1Based - 1, 0, Math.Max(0, TotalPages - 1));
        var item = new BookmarkItem
        {
            Title = title.Trim(),
            TargetPageIndex = pageIdx
        };

        if (parent is not null)
        {
            parent.Children.Add(item);
        }
        else
        {
            Bookmarks.Add(item);
        }

        SaveBookmarksEdit();
    }

    public bool RemoveBookmarkItem(BookmarkItem target)
    {
        if (Bookmarks.Remove(target))
        {
            SaveBookmarksEdit();
            return true;
        }

        foreach (BookmarkItem root in Bookmarks)
        {
            if (RemoveBookmarkRecursive(root.Children, target))
            {
                SaveBookmarksEdit();
                return true;
            }
        }

        return false;
    }

    private static bool RemoveBookmarkRecursive(List<BookmarkItem> list, BookmarkItem target)
    {
        if (list.Remove(target))
        {
            return true;
        }

        foreach (BookmarkItem child in list)
        {
            if (RemoveBookmarkRecursive(child.Children, target))
            {
                return true;
            }
        }
        return false;
    }

    public void UpdateBookmarkItem(BookmarkItem target, string newTitle, int newPage1Based)
    {
        if (string.IsNullOrWhiteSpace(newTitle))
        {
            return;
        }

        target.Title = newTitle.Trim();
        target.TargetPageIndex = Math.Clamp(newPage1Based - 1, 0, Math.Max(0, TotalPages - 1));
        SaveBookmarksEdit();
    }

    public bool MoveBookmarkItem(BookmarkItem target, int delta)
    {
        int rootIdx = Bookmarks.IndexOf(target);
        if (rootIdx >= 0)
        {
            int newIdx = rootIdx + delta;
            if (newIdx >= 0 && newIdx < Bookmarks.Count)
            {
                Bookmarks.Move(rootIdx, newIdx);
                SaveBookmarksEdit();
                return true;
            }
            return false;
        }

        foreach (BookmarkItem root in Bookmarks)
        {
            if (MoveBookmarkRecursive(root.Children, target, delta))
            {
                SaveBookmarksEdit();
                return true;
            }
        }
        return false;
    }

    private static bool MoveBookmarkRecursive(List<BookmarkItem> list, BookmarkItem target, int delta)
    {
        int idx = list.IndexOf(target);
        if (idx >= 0)
        {
            int newIdx = idx + delta;
            if (newIdx >= 0 && newIdx < list.Count)
            {
                (list[idx], list[newIdx]) = (list[newIdx], list[idx]);
                return true;
            }
            return false;
        }

        foreach (BookmarkItem child in list)
        {
            if (MoveBookmarkRecursive(child.Children, target, delta))
            {
                return true;
            }
        }
        return false;
    }

    public IReadOnlyList<SearchMatch> GetMatchesForPage(int pageIndex) =>
        SearchMatches.Where(m => m.PageIndex == pageIndex).ToList();

    public SearchMatch? ActiveMatch =>
        ActiveMatchIndex >= 0 && ActiveMatchIndex < SearchMatches.Count
            ? SearchMatches[ActiveMatchIndex]
            : null;

    [RelayCommand]
    private void OpenFile() => OpenFileRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void Save() => SaveRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void SaveAs() => SaveAsRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void Print() => PrintRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void ToggleReadAloud() => ReadAloudRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void ShowSignatures() => SignatureDialogRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void ZoomIn()
    {
        ZoomMode = ZoomMode.Custom;
        ZoomFactor = Math.Clamp(Math.Round((ZoomFactor + 0.15) * 20.0) / 20.0, 0.25, 4.0);
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    [RelayCommand]
    private void ZoomOut()
    {
        ZoomMode = ZoomMode.Custom;
        ZoomFactor = Math.Clamp(Math.Round((ZoomFactor - 0.15) * 20.0) / 20.0, 0.25, 4.0);
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    [RelayCommand]
    private void ResetZoom()
    {
        ZoomMode = ZoomMode.Custom;
        ZoomFactor = 1.0;
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    [RelayCommand]
    private void SetZoomPercent(string? percentText)
    {
        if (string.IsNullOrWhiteSpace(percentText))
        {
            return;
        }

        string clean = percentText.Trim().TrimEnd('%');
        if (double.TryParse(clean, out double pct))
        {
            ZoomMode = ZoomMode.Custom;
            ZoomFactor = Math.Clamp(pct / 100.0, 0.25, 4.0);
            ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
        }
    }

    [RelayCommand]
    private void FitToWidth()
    {
        ZoomMode = ZoomMode.FitToWidth;
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    [RelayCommand]
    private void FitToPage()
    {
        ZoomMode = ZoomMode.FitToPage;
        ViewportRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    [RelayCommand]
    private void RotateClockwise()
    {
        UserRotationDeltaDegrees = (UserRotationDeltaDegrees + 90) % 360;
    }

    [RelayCommand]
    private void RotateCounterClockwise()
    {
        UserRotationDeltaDegrees = (UserRotationDeltaDegrees + 270) % 360;
    }

    [RelayCommand]
    private void GoToPage(int pageOneBased)
    {
        if (TotalPages <= 0)
        {
            return;
        }

        int clamped = Math.Clamp(pageOneBased, 1, TotalPages);
        CurrentPage = clamped;
        ScrollToPageRequested?.Invoke(this, clamped - 1);
    }

    [RelayCommand]
    private void PreviousPage() => GoToPage(CurrentPage - 1);

    [RelayCommand]
    private void NextPage() => GoToPage(CurrentPage + 1);

    [RelayCommand]
    private void TogglePane(NavigationPaneSection? section)
    {
        if (section is { } target)
        {
            if (IsPaneOpen && SelectedPaneSection == target)
            {
                IsPaneOpen = false;
            }
            else
            {
                SelectedPaneSection = target;
                IsPaneOpen = true;
            }
        }
        else
        {
            IsPaneOpen = !IsPaneOpen;
        }
    }

    [RelayCommand]
    private void OpenSearch()
    {
        IsSearchOpen = true;
        FocusSearchBoxRequested?.Invoke(this, EventArgs.Empty);
    }

    [RelayCommand]
    private void CloseSearch()
    {
        IsSearchOpen = false;
        SearchQuery = string.Empty;
    }

    [RelayCommand]
    private void NextSearchMatch()
    {
        if (SearchMatches.Count == 0)
        {
            return;
        }

        ActiveMatchIndex = (ActiveMatchIndex + 1) % SearchMatches.Count;
        NavigateToSearchMatchRequested?.Invoke(this, SearchMatches[ActiveMatchIndex]);
    }

    [RelayCommand]
    private void PreviousSearchMatch()
    {
        if (SearchMatches.Count == 0)
        {
            return;
        }

        ActiveMatchIndex = (ActiveMatchIndex - 1 + SearchMatches.Count) % SearchMatches.Count;
        NavigateToSearchMatchRequested?.Invoke(this, SearchMatches[ActiveMatchIndex]);
    }

    [RelayCommand]
    private void SelectTool(PdfAnnotationTool tool)
    {
        ActiveTool = ActiveTool == tool && tool != PdfAnnotationTool.Cursor
            ? PdfAnnotationTool.Cursor
            : tool;
    }

    [RelayCommand]
    private void Undo() => _undoRedo.Undo();

    [RelayCommand]
    private void Redo() => _undoRedo.Redo();

    [RelayCommand]
    private void ToggleCaretBrowsing() => IsCaretBrowsingEnabled = !IsCaretBrowsingEnabled;

    [RelayCommand]
    private void ToggleDarkModeInversion() => DarkModePageInversion = !DarkModePageInversion;

    [RelayCommand]
    private void PasteImage() => PasteImageRequested?.Invoke(this, EventArgs.Empty);

    private async void StartBackgroundIndexing(PdfDocumentSession session, string filePath)
    {
        _indexCts?.Cancel();
        _indexCts?.Dispose();
        var cts = new CancellationTokenSource();
        _indexCts = cts;

        IsIndexing = true;
        IndexingStatusText = $"Indexing 0 / {session.PageCount} pages...";

        var progress = new Progress<IndexingProgressInfo>(info =>
        {
            if (cts.IsCancellationRequested || _session != session)
            {
                return;
            }
            if (info.IsCompleted)
            {
                IsIndexing = false;
                IndexingStatusText = $"Indexed {info.TotalPages} pages for instant reopen";
            }
            else
            {
                IndexingStatusText = $"Indexing {info.IndexedPages} / {info.TotalPages} pages...";
            }
        });

        try
        {
            PdfDocumentIndex? built = await PdfLibraryIndexService.Shared.BuildAndSaveIndexAsync(session, progress, cts.Token);
            if (!cts.IsCancellationRequested && _session == session && built is not null)
            {
                _activeDocumentIndex = built;
                IsIndexing = false;
                string doneMsg = $"Indexed {built.PageCount} pages for instant reopen";
                IndexingStatusText = doneMsg;
                _ = ClearIndexingStatusLaterAsync(doneMsg);
            }
        }
        catch (OperationCanceledException)
        {
            // Document closed or switched before indexing completed
        }
        catch (ObjectDisposedException)
        {
            // Session disposed during close
        }
        catch
        {
            if (!cts.IsCancellationRequested && _session == session)
            {
                IsIndexing = false;
                IndexingStatusText = string.Empty;
            }
        }
    }

    private async Task ClearIndexingStatusLaterAsync(string expectedMessage)
    {
        try
        {
            await Task.Delay(3200);
            if (!IsIndexing && IndexingStatusText == expectedMessage)
            {
                IndexingStatusText = string.Empty;
            }
        }
        catch { }
    }

    private void UnloadCurrentSession()
    {
        _indexCts?.Cancel();
        _indexCts?.Dispose();
        _indexCts = null;
        _activeDocumentIndex = null;
        IsIndexing = false;
        IndexingStatusText = string.Empty;
        _searchCts?.Cancel();
        _searchCts?.Dispose();
        _searchCts = null;
        _pageAnnotations.Clear();
        _loadedAnnotationPages.Clear();
        _pageFormFields.Clear();
        _renderCache?.Dispose();
        _renderCache = null;
        _session?.Dispose();
        _session = null;
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        UnloadCurrentSession();
    }
}
