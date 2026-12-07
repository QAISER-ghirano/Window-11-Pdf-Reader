using Microsoft.UI.Xaml.Controls;
using PdfReader.App.ViewModels;

namespace PdfReader.App.Views.Controls;

public sealed partial class ReadAloudBar : UserControl
{
    public ReadAloudViewModel ViewModel
    {
        get => (ReadAloudViewModel)DataContext;
        set => DataContext = value;
    }

    public ReadAloudBar()
    {
        InitializeComponent();
        DataContext = new ReadAloudViewModel();
    }

    public string GetPlayPauseGlyph(bool isPlaying) => isPlaying ? "\uE769" : "\uE768";
}
