using Microsoft.UI;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using PdfReader.App.Services;
using PdfReader.App.ViewModels;
using PdfReader.App.Views.Dialogs;
using PdfReader.Core.Models;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Pickers;
using Windows.Storage.Streams;
using System.Runtime.InteropServices.WindowsRuntime;
using WinRT.Interop;

namespace PdfReader.App.Views;

public sealed partial class MainWindow : Window
{
    private const string TabTransferDataKey = "PdfReader.TabId";
    private static readonly Dictionary<Guid, (MainWindow SourceWindow, PdfTabViewModel Tab)> CrossWindowTransfers = new();

    private readonly WindowManager _windowManager;
    private readonly PdfPrintService _printService;
    private bool _bypassClosePrompt;
    private bool _toolbarPinnedBeforeFullscreen = true;

    // Safe pointer-based tab reordering state (avoids WinUI 3 native CoreDragOperation crash)
    private TabViewItem? _pointerDragTab;
    private uint _pointerDragId;
    private Windows.Foundation.Point _pointerDragStartInStrip;
    private bool _isPointerReorderingTab;

    public MainWindowViewModel ViewModel { get; } = new();

    public MainWindow(WindowManager windowManager, PdfTabViewModel? initialTab = null)
    {
        _windowManager = windowManager;
        InitializeComponent();

        Title = "PDF Reader";
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(CustomDragRegion);

        AppWindow.Title = "PDF Reader";
        AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;

        string icoPath = Path.Combine(AppContext.BaseDirectory, "Assets", "AppIcon.ico");
        if (File.Exists(icoPath))
        {
            AppWindow.SetIcon(icoPath);
        }

        string logoPngPath = Path.Combine(AppContext.BaseDirectory, "Assets", "Square44x44Logo.png");
        if (File.Exists(logoPngPath))
        {
            TitleBarIcon.Source = new BitmapImage(new Uri(logoPngPath));
        }

        AppWindow.Resize(new SizeInt32(1320, 880));
        AppWindow.Closing += OnAppWindowClosing;

        _printService = new PdfPrintService(
            this,
            () => ViewModel.SelectedTab?.Session,
            () => ViewModel.SelectedTab?.CurrentPage ?? 1,
            () => ViewModel.SelectedTab?.DocumentTitle ?? "PDF Document");

        Activated += MainWindow_FirstActivated;

        if (initialTab is not null)
        {
            AddTabToUi(initialTab);
        }
        else
        {
            AddNewEmptyTab();
        }
    }

    private void MainWindow_FirstActivated(object sender, WindowActivatedEventArgs args)
    {
        Activated -= MainWindow_FirstActivated;
        _printService.EnsureRegistered();
    }

    public void ApplyTheme(ElementTheme theme, AppThemeMode mode)
    {
        ViewModel.ThemeMode = mode;
        RootGrid.RequestedTheme = theme;

        bool isDark = theme == ElementTheme.Dark ||
                      (theme == ElementTheme.Default && Application.Current.RequestedTheme == ApplicationTheme.Dark);
        AppWindow.TitleBar.ButtonForegroundColor = isDark ? Colors.White : Colors.Black;
        AppWindow.TitleBar.ButtonHoverForegroundColor = isDark ? Colors.White : Colors.Black;
        AppWindow.TitleBar.ButtonBackgroundColor = Colors.Transparent;
        AppWindow.TitleBar.ButtonInactiveBackgroundColor = Colors.Transparent;
    }

    public async Task OpenFileInTabAsync(string filePath)
    {
        if (!File.Exists(filePath))
        {
            return;
        }

        // Reuse already open tab if same path
        foreach (TabViewItem item in TabsView.TabItems)
        {
            if (item.Content is PdfTabPage page &&
                string.Equals(page.ViewModel.FilePath, filePath, StringComparison.OrdinalIgnoreCase))
            {
                TabsView.SelectedItem = item;
                return;
            }
        }

        // Reuse current empty New Tab if it has no document
        PdfTabViewModel targetVm;
        if (ViewModel.SelectedTab is { HasDocument: false, FilePath: null } emptyTab)
        {
            targetVm = emptyTab;
        }
        else
        {
            targetVm = AddNewEmptyTab();
        }

        string fileName = Path.GetFileName(filePath);
        await targetVm.LoadDocumentAsync(filePath, async isRetry =>
        {
            var dialog = new PasswordPromptDialog(fileName, isRetry, RootGrid.XamlRoot);
            ContentDialogResult result = await dialog.ShowAsync();
            return result == ContentDialogResult.Primary ? dialog.EnteredPassword : null;
        });

        UpdateWindowTitle();
    }

    private PdfTabViewModel AddNewEmptyTab()
    {
        PdfTabViewModel vm = ViewModel.CreateEmptyTab();
        AddTabToUi(vm);
        return vm;
    }

    private void AddTabToUi(PdfTabViewModel vm)
    {
        ViewModel.AttachExistingTab(vm);

        var tabPage = new PdfTabPage
        {
            ViewModel = vm
        };
        var tabItem = new TabViewItem
        {
            Header = vm.TabHeaderText,
            IconSource = new FontIconSource { Glyph = vm.HasDocument ? "\uEA90" : "\uE80F" },
            Content = tabPage,
            Tag = vm
        };

        tabPage.SetToolbarAutoHideState(ViewModel.IsFullScreen, ViewModel.IsToolbarPinned);
        tabPage.OpenFileRequested += async (_, _) => await PromptOpenFileAsync();
        tabPage.OpenSpecificFileRequested += async (_, filePath) => await OpenFileInTabAsync(filePath);
        tabPage.HomeTabRequested += (_, _) => OpenOrFocusHomeTab();
        tabPage.NewTabRequested += (_, _) => AddNewEmptyTab();
        tabPage.CloseTabRequested += async (_, _) => await CloseTabItemAsync(tabItem);
        tabPage.SaveRequested += async (_, _) => await SaveTabAsync(vm, saveAs: false);
        tabPage.SaveAsRequested += async (_, _) => await SaveTabAsync(vm, saveAs: true);
        tabPage.PrintRequested += async (_, _) => await _printService.ShowPrintDialogAsync();
        tabPage.SignatureDialogRequested += async (_, _) => await ShowSignatureDialogAsync(vm);
        tabPage.ToggleFullscreenRequested += (_, _) => ToggleFullscreen();
        tabPage.PinToolbarChangedRequested += (_, pinned) =>
        {
            ViewModel.IsToolbarPinned = pinned;
            ApplyToolbarPinStateToAllTabs();
        };
        tabPage.AppThemeChangeRequested += (_, mode) => _windowManager.ThemeMode = mode;

        AttachSafeTabInteractions(tabItem, vm);

        vm.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(PdfTabViewModel.TabHeaderText) or nameof(PdfTabViewModel.DocumentTitle) or nameof(PdfTabViewModel.HasDocument))
            {
                tabItem.Header = vm.TabHeaderText;
                tabItem.IconSource = new FontIconSource { Glyph = vm.HasDocument ? "\uEA90" : "\uE80F" };
                if (ReferenceEquals(TabsView.SelectedItem, tabItem))
                {
                    UpdateWindowTitle();
                }
            }
        };

        TabsView.TabItems.Add(tabItem);
        TabsView.SelectedItem = tabItem;
        UpdateWindowTitle();
    }

    private void UpdateWindowTitle()
    {
        string title = ViewModel.WindowTitle;
        Title = title;
        AppWindow.Title = title;
    }

    private void OpenOrFocusHomeTab()
    {
        foreach (TabViewItem item in TabsView.TabItems)
        {
            if (item.Content is PdfTabPage page && !page.ViewModel.HasDocument)
            {
                TabsView.SelectedItem = item;
                return;
            }
        }
        AddNewEmptyTab();
    }

    public async Task RunScreenshotCaptureAsync(string outputDir, IReadOnlyList<string> pdfPaths)
    {
        Directory.CreateDirectory(outputDir);
        AppWindow.Resize(new SizeInt32(1820, 1080));
        await Task.Delay(700);

        async Task SaveVisualPngAsync(string fileName, bool isDarkBg)
        {
            Brush? prevBg = RootGrid.Background;
            RootGrid.Background = new SolidColorBrush(isDarkBg
                ? Windows.UI.Color.FromArgb(255, 32, 32, 32)
                : Windows.UI.Color.FromArgb(255, 243, 243, 243));
            await Task.Delay(250);

            var rtb = new RenderTargetBitmap();
            await rtb.RenderAsync(RootGrid);
            IBuffer pixelBuf = await rtb.GetPixelsAsync();
            byte[] pixels = pixelBuf.ToArray();

            string outPath = Path.Combine(outputDir, fileName);
            using (var ms = new InMemoryRandomAccessStream())
            {
                BitmapEncoder encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, ms);
                encoder.SetPixelData(
                    BitmapPixelFormat.Bgra8,
                    BitmapAlphaMode.Premultiplied,
                    (uint)rtb.PixelWidth,
                    (uint)rtb.PixelHeight,
                    96,
                    96,
                    pixels);
                await encoder.FlushAsync();

                ms.Seek(0);
                using var fs = File.Create(outPath);
                await ms.AsStreamForRead().CopyToAsync(fs);
            }

            RootGrid.Background = prevBg;
        }

        // Open secondary showcase PDFs briefly so they index & generate cover thumbnails
        for (int i = pdfPaths.Count - 1; i >= 1; i--)
        {
            await OpenFileInTabAsync(pdfPaths[i]);
            await Task.Delay(1400);
        }

        // Close all indexed demo tabs so the tab bar starts fresh for main showcase PDF
        while (TabsView.TabItems.Count > 0)
        {
            if (TabsView.TabItems[^1] is TabViewItem extra)
            {
                if (extra.Content is PdfTabPage p) p.DetachForDisposal();
                if (extra.Tag is PdfTabViewModel tvm) ViewModel.RemoveTab(tvm);
                TabsView.TabItems.Remove(extra);
            }
        }
        AddNewEmptyTab();

        if (pdfPaths.Count > 0)
        {
            _windowManager.ThemeMode = AppThemeMode.Light;
            await OpenFileInTabAsync(pdfPaths[0]);
            await Task.Delay(2200);

            // 1. Reader with Floating Quick-Annotation Bar (1-9) & Bottom-Right Zoom Bar
            await SaveVisualPngAsync("reader-floating-bar.png", isDarkBg: false);

            // 2. Resizable Contents / Bookmarks / Pages / Security Side Pane open
            if (ViewModel.SelectedTab is { } vm)
            {
                vm.IsPaneOpen = true;
                await Task.Delay(1000);
                await SaveVisualPngAsync("contents-sidebar.png", isDarkBg: false);

                // 3. Dark Mode + Dark Mode Page Inversion
                _windowManager.ThemeMode = AppThemeMode.Dark;
                vm.DarkModePageInversion = true;
                await Task.Delay(1200);
                await SaveVisualPngAsync("dark-mode-reader.png", isDarkBg: true);

                vm.DarkModePageInversion = false;
                vm.IsPaneOpen = false;
            }
        }

        // 4. Home UI Library showing all indexed PDFs & cover thumbnails
        _windowManager.ThemeMode = AppThemeMode.Light;
        OpenOrFocusHomeTab();
        await Task.Delay(1100);
        await SaveVisualPngAsync("home-library.png", isDarkBg: false);
    }

    private void ApplyToolbarPinStateToAllTabs()
    {
        foreach (TabViewItem item in TabsView.TabItems)
        {
            if (item.Content is PdfTabPage page)
            {
                page.SetToolbarAutoHideState(ViewModel.IsFullScreen, ViewModel.IsToolbarPinned);
            }
        }
    }

    private void ToggleFullscreen()
    {
        bool enteringFullScreen = AppWindow.Presenter.Kind != AppWindowPresenterKind.FullScreen;
        if (enteringFullScreen)
        {
            _toolbarPinnedBeforeFullscreen = ViewModel.IsToolbarPinned;
            ViewModel.IsToolbarPinned = false;
            AppWindow.SetPresenter(AppWindowPresenterKind.FullScreen);
            ViewModel.IsFullScreen = true;
            SetTabStripVisible(false);
        }
        else
        {
            AppWindow.SetPresenter(AppWindowPresenterKind.Overlapped);
            ViewModel.IsFullScreen = false;
            ViewModel.IsToolbarPinned = _toolbarPinnedBeforeFullscreen;
            SetTabStripVisible(true);
            SetTitleBar(CustomDragRegion);
        }
        ApplyToolbarPinStateToAllTabs();
    }

    private void SetTabStripVisible(bool visible)
    {
        Grid? tabContainer = FindVisualChildByName<Grid>(TabsView, "TabContainerGrid");
        if (tabContainer is not null)
        {
            tabContainer.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        }
    }

    private static T? FindVisualChildByName<T>(DependencyObject root, string name) where T : FrameworkElement
    {
        int count = VisualTreeHelper.GetChildrenCount(root);
        for (int i = 0; i < count; i++)
        {
            DependencyObject child = VisualTreeHelper.GetChild(root, i);
            if (child is T fe && fe.Name == name)
            {
                return fe;
            }

            T? match = FindVisualChildByName<T>(child, name);
            if (match is not null)
            {
                return match;
            }
        }
        return null;
    }

    private async Task PromptOpenFileAsync()
    {
        var picker = new FileOpenPicker
        {
            SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
            ViewMode = PickerViewMode.List
        };
        picker.FileTypeFilter.Add(".pdf");
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));

        StorageFile? file = await picker.PickSingleFileAsync();
        if (file is not null)
        {
            await OpenFileInTabAsync(file.Path);
        }
    }

    private async Task<bool> SaveTabAsync(PdfTabViewModel vm, bool saveAs)
    {
        if (!vm.HasDocument)
        {
            return false;
        }

        string? targetPath = vm.FilePath;
        if (saveAs || string.IsNullOrWhiteSpace(targetPath))
        {
            var picker = new FileSavePicker
            {
                SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
                SuggestedFileName = Path.GetFileNameWithoutExtension(vm.DocumentTitle)
            };
            picker.FileTypeChoices.Add("PDF Document", new List<string> { ".pdf" });
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));

            StorageFile? file = await picker.PickSaveFileAsync();
            if (file is null)
            {
                return false;
            }
            targetPath = file.Path;
        }

        return await vm.SaveToPathAsync(targetPath);
    }

    private async Task ShowSignatureDialogAsync(PdfTabViewModel vm)
    {
        var dialog = new SignatureDetailsDialog(
            vm.Signatures.ToList(),
            vm.Permissions,
            RootGrid.XamlRoot);
        await dialog.ShowAsync();
    }

    private async Task<bool> ConfirmCloseTabAsync(PdfTabViewModel vm)
    {
        if (!vm.HasUnsavedChanges)
        {
            return true;
        }

        UnsavedChangesChoice choice = await UnsavedChangesDialog.ShowAsync(vm.DocumentTitle, RootGrid.XamlRoot);
        return choice switch
        {
            UnsavedChangesChoice.Save => await SaveTabAsync(vm, saveAs: false),
            UnsavedChangesChoice.Discard => true,
            _ => false
        };
    }

    private void OnAddTabButtonClick(TabView sender, object args) => AddNewEmptyTab();

    private async void OnTabCloseRequested(TabView sender, TabViewTabCloseRequestedEventArgs args)
    {
        await CloseTabItemAsync(args.Tab);
    }

    private async Task CloseTabItemAsync(TabViewItem tabItem)
    {
        try
        {
            if (tabItem.Tag is not PdfTabViewModel vm)
            {
                return;
            }

            if (!await ConfirmCloseTabAsync(vm))
            {
                return;
            }

            CrossWindowTransfers.Remove(vm.TabId);
            if (tabItem.Content is PdfTabPage closingPage)
            {
                closingPage.DetachForDisposal();
            }

            TabsView.TabItems.Remove(tabItem);
            ViewModel.RemoveTab(vm);
            vm.Dispose();

            if (TabsView.TabItems.Count == 0)
            {
                _bypassClosePrompt = true;
                Close();
            }
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("CloseTabItemAsync", ex);
        }
    }

    private void OnTabsSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (TabsView.SelectedItem is TabViewItem { Tag: PdfTabViewModel vm })
        {
            ViewModel.SelectedTab = vm;
            UpdateWindowTitle();
        }
    }

    private void AttachSafeTabInteractions(TabViewItem tabItem, PdfTabViewModel vm)
    {
        // 1. Acrylic context menu for tab operations (reorder, move to new window, close)
        var menu = new MenuFlyout
        {
            ShouldConstrainToRootBounds = false,
            MenuFlyoutPresenterStyle = (Style)Application.Current.Resources["AcrylicMenuFlyoutPresenterStyle"],
            SystemBackdrop = new DesktopAcrylicBackdrop()
        };

        var newTabItem = new MenuFlyoutItem
        {
            Text = "New tab",
            Icon = new FontIcon { Glyph = "\uE710" }
        };
        newTabItem.Click += (_, _) => AddNewEmptyTab();

        var moveNewWinItem = new MenuFlyoutItem
        {
            Text = "Move tab to new window",
            Icon = new FontIcon { Glyph = "\uE8A7" }
        };
        moveNewWinItem.Click += (_, _) => MoveTabToNewWindow(tabItem, vm);

        var moveLeftItem = new MenuFlyoutItem
        {
            Text = "Move tab left",
            Icon = new FontIcon { Glyph = "\uE76B" }
        };
        moveLeftItem.Click += (_, _) => MoveTabByOffset(tabItem, -1);

        var moveRightItem = new MenuFlyoutItem
        {
            Text = "Move tab right",
            Icon = new FontIcon { Glyph = "\uE76C" }
        };
        moveRightItem.Click += (_, _) => MoveTabByOffset(tabItem, +1);

        var closeItem = new MenuFlyoutItem
        {
            Text = "Close tab",
            Icon = new FontIcon { Glyph = "\uE711" }
        };
        closeItem.Click += async (_, _) => await CloseTabItemAsync(tabItem);

        var closeOthersItem = new MenuFlyoutItem
        {
            Text = "Close other tabs"
        };
        closeOthersItem.Click += async (_, _) =>
        {
            var others = TabsView.TabItems.OfType<TabViewItem>().Where(t => !ReferenceEquals(t, tabItem)).ToList();
            foreach (TabViewItem other in others)
            {
                await CloseTabItemAsync(other);
            }
        };

        menu.Opening += (_, _) =>
        {
            int idx = TabsView.TabItems.IndexOf(tabItem);
            int count = TabsView.TabItems.Count;
            moveNewWinItem.IsEnabled = count > 1;
            moveLeftItem.IsEnabled = idx > 0;
            moveRightItem.IsEnabled = idx >= 0 && idx < count - 1;
            closeOthersItem.IsEnabled = count > 1;
        };

        menu.Items.Add(newTabItem);
        menu.Items.Add(moveNewWinItem);
        menu.Items.Add(moveLeftItem);
        menu.Items.Add(moveRightItem);
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(closeItem);
        menu.Items.Add(closeOthersItem);
        tabItem.ContextFlyout = menu;

        // 2. Pure pointer-based horizontal reordering (ignores accidental downward drags into the PDF canvas)
        tabItem.PointerPressed += (_, e) =>
        {
            PointerPoint pp = e.GetCurrentPoint(TabsView);
            if (!pp.Properties.IsLeftButtonPressed || TabsView.TabItems.Count <= 1)
            {
                return;
            }

            if (e.OriginalSource is DependencyObject src && IsInsideButton(src, tabItem))
            {
                return;
            }

            _pointerDragTab = tabItem;
            _pointerDragId = e.Pointer.PointerId;
            _pointerDragStartInStrip = pp.Position;
            _isPointerReorderingTab = false;
            tabItem.CapturePointer(e.Pointer);
        };

        tabItem.PointerMoved += (_, e) =>
        {
            if (!ReferenceEquals(_pointerDragTab, tabItem) || e.Pointer.PointerId != _pointerDragId)
            {
                return;
            }

            Windows.Foundation.Point pos = e.GetCurrentPoint(TabsView).Position;
            double dx = pos.X - _pointerDragStartInStrip.X;
            double dy = pos.Y - _pointerDragStartInStrip.Y;

            // Ignore accidental micro-drags or downward drags into the middle of the PDF viewer
            if (!_isPointerReorderingTab)
            {
                if (Math.Abs(dx) < 18.0 || Math.Abs(dy) > 36.0)
                {
                    return;
                }
                _isPointerReorderingTab = true;
                tabItem.Opacity = 0.82;
            }

            int currentIndex = TabsView.TabItems.IndexOf(tabItem);
            if (currentIndex < 0)
            {
                return;
            }

            for (int i = 0; i < TabsView.TabItems.Count; i++)
            {
                if (i == currentIndex || TabsView.TabItems[i] is not TabViewItem neighbor || neighbor.ActualWidth <= 0)
                {
                    continue;
                }

                Windows.Foundation.Point neighborOrigin = neighbor.TransformToVisual(TabsView).TransformPoint(new Windows.Foundation.Point(0, 0));
                double neighborMid = neighborOrigin.X + neighbor.ActualWidth * 0.5;

                if ((i < currentIndex && pos.X < neighborMid) ||
                    (i > currentIndex && pos.X > neighborMid))
                {
                    TabsView.TabItems.RemoveAt(currentIndex);
                    TabsView.TabItems.Insert(i, tabItem);
                    ViewModel.MoveTab(currentIndex, i);
                    TabsView.SelectedItem = tabItem;
                    _pointerDragStartInStrip = pos;
                    break;
                }
            }
        };

        void EndPointerTabDrag(Pointer ptr)
        {
            if (!ReferenceEquals(_pointerDragTab, tabItem))
            {
                return;
            }

            tabItem.Opacity = 1.0;
            _pointerDragTab = null;
            _isPointerReorderingTab = false;
            try { tabItem.ReleasePointerCapture(ptr); } catch { }
        }

        tabItem.PointerReleased += (_, e) => EndPointerTabDrag(e.Pointer);
        tabItem.PointerCanceled += (_, e) => EndPointerTabDrag(e.Pointer);
        tabItem.PointerCaptureLost += (_, _) =>
        {
            if (ReferenceEquals(_pointerDragTab, tabItem))
            {
                tabItem.Opacity = 1.0;
                _pointerDragTab = null;
                _isPointerReorderingTab = false;
            }
        };
    }

    private static bool IsInsideButton(DependencyObject source, DependencyObject stopAt)
    {
        DependencyObject? cur = source;
        while (cur is not null && !ReferenceEquals(cur, stopAt))
        {
            if (cur is Button)
            {
                return true;
            }
            cur = VisualTreeHelper.GetParent(cur);
        }
        return false;
    }

    private void MoveTabByOffset(TabViewItem tabItem, int delta)
    {
        int idx = TabsView.TabItems.IndexOf(tabItem);
        int target = idx + delta;
        if (idx < 0 || target < 0 || target >= TabsView.TabItems.Count)
        {
            return;
        }

        TabsView.TabItems.RemoveAt(idx);
        TabsView.TabItems.Insert(target, tabItem);
        ViewModel.MoveTab(idx, target);
        TabsView.SelectedItem = tabItem;
    }

    private void MoveTabToNewWindow(TabViewItem tabItem, PdfTabViewModel vm)
    {
        if (TabsView.TabItems.Count <= 1)
        {
            return;
        }

        DispatcherQueue.TryEnqueue(() =>
        {
            try
            {
                if (TabsView.TabItems.Count <= 1 || !TabsView.TabItems.Contains(tabItem))
                {
                    return;
                }

                CrossWindowTransfers.Remove(vm.TabId);
                if (tabItem.Content is PdfTabPage oldPage)
                {
                    oldPage.DetachForDisposal();
                }

                TabsView.TabItems.Remove(tabItem);
                ViewModel.RemoveTab(vm);
                _windowManager.CreateWindow(vm);
            }
            catch (Exception ex)
            {
                App.WriteCrashLog("MoveTabToNewWindow", ex);
            }
        });
    }

    private void OnRootDragOver(object sender, DragEventArgs e)
    {
        try
        {
            e.AcceptedOperation = e.DataView is not null && e.DataView.Contains(StandardDataFormats.StorageItems)
                ? DataPackageOperation.Copy
                : DataPackageOperation.None;
        }
        catch
        {
            e.AcceptedOperation = DataPackageOperation.None;
        }
    }

    private async void OnRootDrop(object sender, DragEventArgs e)
    {
        try
        {
            if (!e.DataView.Contains(StandardDataFormats.StorageItems))
            {
                return;
            }

            IReadOnlyList<IStorageItem> items = await e.DataView.GetStorageItemsAsync();
            foreach (IStorageItem item in items)
            {
                if (item is StorageFile file &&
                    string.Equals(Path.GetExtension(file.Path), ".pdf", StringComparison.OrdinalIgnoreCase))
                {
                    await OpenFileInTabAsync(file.Path);
                }
            }
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("OnRootDrop", ex);
        }
    }

    private async void OnAppWindowClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        try
        {
            if (_bypassClosePrompt)
            {
                CleanupAllTabs();
                return;
            }

            var dirtyTabs = TabsView.TabItems
                .OfType<TabViewItem>()
                .Select(t => t.Tag as PdfTabViewModel)
                .Where(vm => vm is { HasUnsavedChanges: true })
                .Cast<PdfTabViewModel>()
                .ToList();

            if (dirtyTabs.Count == 0)
            {
                CleanupAllTabs();
                return;
            }

            args.Cancel = true;
            foreach (PdfTabViewModel vm in dirtyTabs)
            {
                if (!await ConfirmCloseTabAsync(vm))
                {
                    return;
                }
            }

            _bypassClosePrompt = true;
            CleanupAllTabs();
            Close();
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("OnAppWindowClosing", ex);
        }
    }

    private void CleanupAllTabs()
    {
        _printService.Dispose();
        foreach (TabViewItem item in TabsView.TabItems.OfType<TabViewItem>())
        {
            if (item.Content is PdfTabPage page)
            {
                page.DetachForDisposal();
            }
            if (item.Tag is PdfTabViewModel vm)
            {
                CrossWindowTransfers.Remove(vm.TabId);
                vm.Dispose();
            }
        }
        TabsView.TabItems.Clear();
    }
}
