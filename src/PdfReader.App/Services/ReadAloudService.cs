using Microsoft.UI.Dispatching;
using PdfReader.App.ViewModels;
using PdfReader.Core.Models;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Media.SpeechSynthesis;

namespace PdfReader.App.Services;

/// <summary>
/// Synchronizes Windows SpeechSynthesis TTS audio playback with exact PDF character-box
/// word and sentence boundary highlighting using TimedMetadataTracks.
/// </summary>
public sealed class ReadAloudService : IDisposable
{
    private readonly ReadAloudViewModel _viewModel;
    private readonly DispatcherQueue _dispatcherQueue;
    private readonly MediaPlayer _mediaPlayer;
    private readonly EventHandler _playPauseHandler;
    private readonly EventHandler _prevHandler;
    private readonly EventHandler _nextHandler;
    private readonly EventHandler _stopHandler;
    private readonly EventHandler _voiceSpeedHandler;
    private SpeechSynthesizer? _synthesizer;
    private IReadOnlyList<ReadingParagraph> _paragraphs = Array.Empty<ReadingParagraph>();
    private MediaPlaybackItem? _currentItem;
    private int _currentParagraphIndex;
    private int _playbackSessionId;
    private bool _disposed;

    public event EventHandler<int>? NavigateToPageRequested;

    public ReadAloudService(ReadAloudViewModel viewModel, DispatcherQueue dispatcherQueue)
    {
        _viewModel = viewModel;
        _dispatcherQueue = dispatcherQueue;
        _mediaPlayer = new MediaPlayer
        {
            AutoPlay = false
        };
        _mediaPlayer.MediaEnded += MediaPlayer_MediaEnded;

        _playPauseHandler = (_, _) => TogglePlayPause();
        _prevHandler = (_, _) => _ = JumpRelativeAsync(-1);
        _nextHandler = (_, _) => _ = JumpRelativeAsync(1);
        _stopHandler = (_, _) => Stop();
        _voiceSpeedHandler = (_, _) => _ = ApplySettingsAndReplayIfActiveAsync();

        _viewModel.PlayPauseRequested += _playPauseHandler;
        _viewModel.PreviousParagraphRequested += _prevHandler;
        _viewModel.NextParagraphRequested += _nextHandler;
        _viewModel.StopRequested += _stopHandler;
        _viewModel.VoiceOrSpeedChanged += _voiceSpeedHandler;
    }

    public async Task StartAsync(IReadOnlyList<ReadingParagraph> paragraphs, int startParagraphIndex = 0)
    {
        if (_disposed || paragraphs.Count == 0)
        {
            return;
        }

        _paragraphs = paragraphs;
        _viewModel.TotalParagraphs = paragraphs.Count;
        _viewModel.IsActive = true;

        int clamped = Math.Clamp(startParagraphIndex, 0, paragraphs.Count - 1);
        await PlayParagraphAsync(clamped);
    }

    public void TogglePlayPause()
    {
        if (_disposed || !_viewModel.IsActive || _paragraphs.Count == 0)
        {
            return;
        }

        try
        {
            if (_viewModel.IsPlaying)
            {
                SafePauseAndClearMedia(clearSource: false);
                _viewModel.IsPlaying = false;
            }
            else
            {
                if (_mediaPlayer.Source is null)
                {
                    _ = PlayParagraphAsync(_currentParagraphIndex);
                }
                else
                {
                    _mediaPlayer.Play();
                    _viewModel.IsPlaying = true;
                }
            }
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("ReadAloudService.TogglePlayPause", ex);
        }
    }

    public async Task JumpRelativeAsync(int delta)
    {
        if (_disposed || _paragraphs.Count == 0)
        {
            return;
        }

        int next = Math.Clamp(_currentParagraphIndex + delta, 0, _paragraphs.Count - 1);
        await PlayParagraphAsync(next);
    }

    public void Stop()
    {
        if (_disposed)
        {
            return;
        }

        _playbackSessionId++;
        SafePauseAndClearMedia(clearSource: true);
        DetachCurrentItem();
        _viewModel.IsPlaying = false;
        _viewModel.ActiveSentenceRects = Array.Empty<PdfRect>();
        _viewModel.ActiveWordRects = Array.Empty<PdfRect>();
    }

    private async Task ApplySettingsAndReplayIfActiveAsync()
    {
        if (_disposed || !_viewModel.IsActive || _paragraphs.Count == 0)
        {
            return;
        }

        if (_viewModel.IsPlaying)
        {
            await PlayParagraphAsync(_currentParagraphIndex);
        }
        else
        {
            // Keep MediaPlayer paused at current paragraph so next Play uses new voice/rate
            SafePauseAndClearMedia(clearSource: true);
            DetachCurrentItem();
        }
    }

    private void SafePauseAndClearMedia(bool clearSource)
    {
        try
        {
            if (_mediaPlayer.Source is not null)
            {
                _mediaPlayer.Pause();
            }
        }
        catch
        {
            // WinRT MediaPlayer.Pause throws E_ABORT (0x80004004) when media session is idle/aborted
        }

        if (clearSource)
        {
            try
            {
                _mediaPlayer.Source = null;
            }
            catch
            {
                // Ignore teardown race
            }
        }
    }

    private async Task PlayParagraphAsync(int index)
    {
        if (_disposed || index < 0 || index >= _paragraphs.Count)
        {
            return;
        }

        int sessionId = ++_playbackSessionId;
        _currentParagraphIndex = index;
        ReadingParagraph paragraph = _paragraphs[index];

        _viewModel.CurrentParagraphIndex = index;
        _viewModel.CurrentPageIndex = paragraph.PageIndex;
        _viewModel.ActiveSentenceRects = paragraph.ParagraphRects;
        _viewModel.ActiveWordRects = Array.Empty<PdfRect>();

        NavigateToPageRequested?.Invoke(this, paragraph.PageIndex);

        _synthesizer?.Dispose();
        _synthesizer = new SpeechSynthesizer();
        _synthesizer.Options.IncludeWordBoundaryMetadata = true;
        _synthesizer.Options.IncludeSentenceBoundaryMetadata = true;
        _synthesizer.Options.SpeakingRate = Math.Clamp(_viewModel.Speed, 0.5, 2.5);

        if (_viewModel.SelectedVoice is { } voiceOption)
        {
            VoiceInformation? voice = SpeechSynthesizer.AllVoices
                .FirstOrDefault(v => string.Equals(v.Id, voiceOption.Id, StringComparison.OrdinalIgnoreCase));
            if (voice is not null)
            {
                _synthesizer.Voice = voice;
            }
        }

        SpeechSynthesisStream stream = await _synthesizer.SynthesizeTextToStreamAsync(paragraph.Text);
        if (_disposed || sessionId != _playbackSessionId)
        {
            stream.Dispose();
            return;
        }

        DetachCurrentItem();

        var mediaSource = MediaSource.CreateFromStream(stream, stream.ContentType);
        var playbackItem = new MediaPlaybackItem(mediaSource);

        foreach (TimedMetadataTrack track in playbackItem.TimedMetadataTracks)
        {
            if (track.TimedMetadataKind == TimedMetadataKind.Speech)
            {
                track.CueEntered += (sender, args) => OnSpeechCueEntered(sessionId, paragraph, args);
            }
        }

        for (uint i = 0; i < playbackItem.TimedMetadataTracks.Count; i++)
        {
            if (playbackItem.TimedMetadataTracks[(int)i].TimedMetadataKind == TimedMetadataKind.Speech)
            {
                playbackItem.TimedMetadataTracks.SetPresentationMode(i, TimedMetadataTrackPresentationMode.ApplicationPresented);
            }
        }

        _currentItem = playbackItem;
        _mediaPlayer.Source = playbackItem;
        _mediaPlayer.Play();
        _viewModel.IsPlaying = true;
    }

    private void OnSpeechCueEntered(int sessionId, ReadingParagraph paragraph, MediaCueEventArgs args)
    {
        if (_disposed || sessionId != _playbackSessionId || args.Cue is not SpeechCue speechCue)
        {
            return;
        }

        int start = speechCue.StartPositionInInput ?? -1;
        int end = speechCue.EndPositionInInput ?? -1;
        if (start < 0 || end < start)
        {
            return;
        }

        int length = Math.Max(1, end - start);

        // Distinguish sentence cues vs word cues by span coverage and matching words
        List<PdfRect> matchedWordRects = new();
        foreach (ReadingWordSpan word in paragraph.Words)
        {
            int wordEnd = word.TextStart + word.TextLength;
            if (word.TextStart < start + length && wordEnd > start)
            {
                matchedWordRects.AddRange(word.Rects);
            }
        }

        if (matchedWordRects.Count == 0)
        {
            return;
        }

        bool isSentenceCue = matchedWordRects.Count > 3 && length > 24;
        _dispatcherQueue.TryEnqueue(() =>
        {
            if (_disposed || sessionId != _playbackSessionId)
            {
                return;
            }

            if (isSentenceCue)
            {
                _viewModel.ActiveSentenceRects = matchedWordRects;
            }
            else
            {
                _viewModel.ActiveWordRects = matchedWordRects;
            }
        });
    }

    private void MediaPlayer_MediaEnded(MediaPlayer sender, object args)
    {
        int sessionId = _playbackSessionId;
        _dispatcherQueue.TryEnqueue(async () =>
        {
            if (_disposed || sessionId != _playbackSessionId)
            {
                return;
            }

            if (_currentParagraphIndex + 1 < _paragraphs.Count)
            {
                await PlayParagraphAsync(_currentParagraphIndex + 1);
            }
            else
            {
                _viewModel.IsPlaying = false;
                _viewModel.ActiveWordRects = Array.Empty<PdfRect>();
            }
        });
    }

    private void DetachCurrentItem()
    {
        if (_currentItem is not null)
        {
            _currentItem.Source?.Dispose();
            _currentItem = null;
        }
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        _playbackSessionId++;

        _viewModel.PlayPauseRequested -= _playPauseHandler;
        _viewModel.PreviousParagraphRequested -= _prevHandler;
        _viewModel.NextParagraphRequested -= _nextHandler;
        _viewModel.StopRequested -= _stopHandler;
        _viewModel.VoiceOrSpeedChanged -= _voiceSpeedHandler;

        try { _mediaPlayer.MediaEnded -= MediaPlayer_MediaEnded; } catch { }
        SafePauseAndClearMedia(clearSource: true);
        DetachCurrentItem();
        try { _mediaPlayer.Dispose(); } catch { }
        try { _synthesizer?.Dispose(); } catch { }
    }
}
