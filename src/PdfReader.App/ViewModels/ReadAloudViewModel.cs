using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using PdfReader.Core.Models;
using System.Collections.ObjectModel;
using Windows.Media.SpeechSynthesis;

namespace PdfReader.App.ViewModels;

public sealed record VoiceOptionItem(string Id, string DisplayName, string Language, VoiceGender Gender);

public sealed partial class ReadAloudViewModel : ObservableObject
{
    [ObservableProperty]
    private bool _isActive;

    [ObservableProperty]
    private bool _isPlaying;

    [ObservableProperty]
    private double _speed = 1.0;

    [ObservableProperty]
    private VoiceOptionItem? _selectedVoice;

    [ObservableProperty]
    private int _currentParagraphIndex;

    [ObservableProperty]
    private int _totalParagraphs;

    [ObservableProperty]
    private int _currentPageIndex;

    [ObservableProperty]
    private IReadOnlyList<PdfRect> _activeSentenceRects = Array.Empty<PdfRect>();

    [ObservableProperty]
    private IReadOnlyList<PdfRect> _activeWordRects = Array.Empty<PdfRect>();

    public ObservableCollection<VoiceOptionItem> AvailableVoices { get; } = new();

    public string SpeedLabel => $"{Speed:0.##}x";

    public string ProgressLabel => TotalParagraphs > 0
        ? $"Page {CurrentPageIndex + 1} · {CurrentParagraphIndex + 1} / {TotalParagraphs}"
        : "Ready";

    public event EventHandler? PlayPauseRequested;
    public event EventHandler? PreviousParagraphRequested;
    public event EventHandler? NextParagraphRequested;
    public event EventHandler? StopRequested;
    public event EventHandler? VoiceOrSpeedChanged;

    public ReadAloudViewModel()
    {
        LoadSystemVoices();
    }

    public void LoadSystemVoices()
    {
        AvailableVoices.Clear();
        VoiceInformation defaultVoice = SpeechSynthesizer.DefaultVoice;
        VoiceOptionItem? defaultItem = null;

        foreach (VoiceInformation voice in SpeechSynthesizer.AllVoices)
        {
            var item = new VoiceOptionItem(voice.Id, $"{voice.DisplayName} ({voice.Language})", voice.Language, voice.Gender);
            AvailableVoices.Add(item);
            if (voice.Id == defaultVoice.Id)
            {
                defaultItem = item;
            }
        }

        SelectedVoice ??= defaultItem ?? AvailableVoices.FirstOrDefault();
    }

    partial void OnSpeedChanged(double value)
    {
        OnPropertyChanged(nameof(SpeedLabel));
        VoiceOrSpeedChanged?.Invoke(this, EventArgs.Empty);
    }

    partial void OnSelectedVoiceChanged(VoiceOptionItem? value)
    {
        VoiceOrSpeedChanged?.Invoke(this, EventArgs.Empty);
    }

    partial void OnCurrentParagraphIndexChanged(int value) => OnPropertyChanged(nameof(ProgressLabel));
    partial void OnTotalParagraphsChanged(int value) => OnPropertyChanged(nameof(ProgressLabel));
    partial void OnCurrentPageIndexChanged(int value) => OnPropertyChanged(nameof(ProgressLabel));

    [RelayCommand]
    private void TogglePlayPause() => PlayPauseRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void PreviousParagraph() => PreviousParagraphRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void NextParagraph() => NextParagraphRequested?.Invoke(this, EventArgs.Empty);

    [RelayCommand]
    private void Stop()
    {
        IsPlaying = false;
        IsActive = false;
        ActiveSentenceRects = Array.Empty<PdfRect>();
        ActiveWordRects = Array.Empty<PdfRect>();
        StopRequested?.Invoke(this, EventArgs.Empty);
    }
}
