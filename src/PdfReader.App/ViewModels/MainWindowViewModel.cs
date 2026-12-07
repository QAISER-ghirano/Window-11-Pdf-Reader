using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using PdfReader.Core.Models;
using System.Collections.ObjectModel;

namespace PdfReader.App.ViewModels;

public sealed partial class MainWindowViewModel : ObservableObject
{
    [ObservableProperty]
    private PdfTabViewModel? _selectedTab;

    [ObservableProperty]
    private AppThemeMode _themeMode = AppThemeMode.System;

    [ObservableProperty]
    private bool _isFullScreen;

    [ObservableProperty]
    private bool _isToolbarPinned = true;

    public ObservableCollection<PdfTabViewModel> Tabs { get; } = new();

    public string WindowTitle =>
        SelectedTab is { HasDocument: true } tab
            ? $"{tab.DocumentTitle} - PDF Reader"
            : "PDF Reader";

    partial void OnSelectedTabChanged(PdfTabViewModel? value)
    {
        OnPropertyChanged(nameof(WindowTitle));
    }

    public PdfTabViewModel CreateEmptyTab()
    {
        var tab = new PdfTabViewModel();
        tab.PropertyChanged += (_, e) =>
        {
            if (tab == SelectedTab && e.PropertyName == nameof(PdfTabViewModel.DocumentTitle))
            {
                OnPropertyChanged(nameof(WindowTitle));
            }
        };
        Tabs.Add(tab);
        SelectedTab = tab;
        return tab;
    }

    public void AttachExistingTab(PdfTabViewModel tab)
    {
        if (!Tabs.Contains(tab))
        {
            Tabs.Add(tab);
        }
        SelectedTab = tab;
        OnPropertyChanged(nameof(WindowTitle));
    }

    public void RemoveTab(PdfTabViewModel tab)
    {
        int idx = Tabs.IndexOf(tab);
        if (idx < 0)
        {
            return;
        }

        Tabs.RemoveAt(idx);
        if (Tabs.Count > 0)
        {
            SelectedTab = Tabs[Math.Clamp(idx, 0, Tabs.Count - 1)];
        }
        else
        {
            SelectedTab = null;
        }
        OnPropertyChanged(nameof(WindowTitle));
    }

    public void MoveTab(int oldIndex, int newIndex)
    {
        if (oldIndex < 0 || oldIndex >= Tabs.Count ||
            newIndex < 0 || newIndex >= Tabs.Count ||
            oldIndex == newIndex)
        {
            return;
        }

        Tabs.Move(oldIndex, newIndex);
    }

    [RelayCommand]
    private void SetTheme(AppThemeMode mode) => ThemeMode = mode;

    [RelayCommand]
    private void ToggleToolbarPinned() => IsToolbarPinned = !IsToolbarPinned;
}
