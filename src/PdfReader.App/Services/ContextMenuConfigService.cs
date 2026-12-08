using System.Text.Json;
using System.Text.Json.Serialization;

namespace PdfReader.App.Services;

[JsonConverter(typeof(JsonStringEnumConverter))]
public enum ContextMenuActionId
{
    CopyText = 0,
    HighlightSelection = 1,
    QuickPen = 2,
    QuickShapes = 3,
    AddTextHere = 4,
    AddNoteHere = 5,
    ZoomIn = 6,
    ZoomOut = 7,
    FitToWidth = 8,
    RotateClockwise = 9,
    ReadAloudFromPage = 10,
    PrintDocument = 11,
    CustomTextStamp = 12,
    PasteImageHere = 13
}

public sealed class ContextMenuItemConfig
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public ContextMenuActionId Action { get; set; }
    public string Label { get; set; } = string.Empty;
    public bool IsVisible { get; set; } = true;
    public string? CustomText { get; set; }

    public ContextMenuItemConfig Clone() => new()
    {
        Id = Id,
        Action = Action,
        Label = Label,
        IsVisible = IsVisible,
        CustomText = CustomText
    };
}

/// <summary>
/// Persists user-customized right-click PDF page context menu order, visibility, labels,
/// and custom quick-text stamps in %LOCALAPPDATA%\PdfReader\context-menu.json.
/// </summary>
public static class ContextMenuConfigService
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        WriteIndented = true
    };

    private static readonly string ConfigPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "PdfReader",
        "context-menu.json");

    private static List<ContextMenuItemConfig>? _cachedItems;

    public static event EventHandler? ConfigChanged;

    public static IReadOnlyList<ContextMenuItemConfig> GetItems()
    {
        if (_cachedItems is null)
        {
            _cachedItems = LoadFromDisk();
        }
        return _cachedItems.Select(i => i.Clone()).ToList();
    }

    public static List<ContextMenuItemConfig> CreateDefaultItems() => new()
    {
        new() { Id = "copy", Action = ContextMenuActionId.CopyText, Label = "Copy", IsVisible = true },
        new() { Id = "highlight", Action = ContextMenuActionId.HighlightSelection, Label = "Highlight", IsVisible = true },
        new() { Id = "pen", Action = ContextMenuActionId.QuickPen, Label = "Draw with Pen", IsVisible = true },
        new() { Id = "shapes", Action = ContextMenuActionId.QuickShapes, Label = "Shapes", IsVisible = true },
        new() { Id = "addtext", Action = ContextMenuActionId.AddTextHere, Label = "Add text box here", IsVisible = true },
        new() { Id = "pasteimage", Action = ContextMenuActionId.PasteImageHere, Label = "Paste image here", IsVisible = true },
        new() { Id = "addnote", Action = ContextMenuActionId.AddNoteHere, Label = "Add comment here", IsVisible = true },
        new() { Id = "zoomin", Action = ContextMenuActionId.ZoomIn, Label = "Zoom in", IsVisible = true },
        new() { Id = "zoomout", Action = ContextMenuActionId.ZoomOut, Label = "Zoom out", IsVisible = true },
        new() { Id = "fitwidth", Action = ContextMenuActionId.FitToWidth, Label = "Fit to width", IsVisible = false },
        new() { Id = "rotate", Action = ContextMenuActionId.RotateClockwise, Label = "Rotate clockwise", IsVisible = true },
        new() { Id = "readaloud", Action = ContextMenuActionId.ReadAloudFromPage, Label = "Read aloud from this page", IsVisible = true },
        new() { Id = "print", Action = ContextMenuActionId.PrintDocument, Label = "Print...", IsVisible = false }
    };

    public static void SaveItems(IEnumerable<ContextMenuItemConfig> items)
    {
        List<ContextMenuItemConfig> list = items
            .Where(i => !string.IsNullOrWhiteSpace(i.Label))
            .Select(i => i.Clone())
            .ToList();

        if (list.Count == 0)
        {
            list = CreateDefaultItems();
        }

        _cachedItems = list;
        try
        {
            string? dir = Path.GetDirectoryName(ConfigPath);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            File.WriteAllText(ConfigPath, JsonSerializer.Serialize(list, JsonOptions));
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("ContextMenuConfigService.SaveItems", ex);
        }

        ConfigChanged?.Invoke(null, EventArgs.Empty);
    }

    public static void ResetToDefaults() => SaveItems(CreateDefaultItems());

    private static List<ContextMenuItemConfig> LoadFromDisk()
    {
        try
        {
            if (File.Exists(ConfigPath))
            {
                string json = File.ReadAllText(ConfigPath);
                List<ContextMenuItemConfig>? loaded = JsonSerializer.Deserialize<List<ContextMenuItemConfig>>(json, JsonOptions);
                if (loaded is { Count: > 0 })
                {
                    // Ensure newly added built-in actions appear for upgrading users
                    List<ContextMenuItemConfig> defaults = CreateDefaultItems();
                    foreach (ContextMenuItemConfig def in defaults)
                    {
                        if (!loaded.Any(x => x.Action == def.Action && x.Action != ContextMenuActionId.CustomTextStamp))
                        {
                            loaded.Add(def);
                        }
                    }
                    return loaded;
                }
            }
        }
        catch
        {
            // Fall back to defaults on corrupted config
        }

        return CreateDefaultItems();
    }
}
