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

public sealed class ContextMenuSettings
{
    public double MenuWidth { get; set; } = 256.0;
    public double MenuMaxHeight { get; set; } = 460.0;
    public double ItemFontSize { get; set; } = 13.0;
    public List<ContextMenuItemConfig> Items { get; set; } = new();

    public ContextMenuSettings Clone() => new()
    {
        MenuWidth = MenuWidth,
        MenuMaxHeight = MenuMaxHeight,
        ItemFontSize = ItemFontSize,
        Items = Items.Select(i => i.Clone()).ToList()
    };
}

/// <summary>
/// Persists user-customized right-click PDF page context menu dimensions, font scale,
/// order, visibility, labels, added/removed actions, and custom quick-text stamps
/// in %LOCALAPPDATA%\PdfReader\context-menu.json.
/// </summary>
public static class ContextMenuConfigService
{
    public const double MinMenuWidth = 190.0;
    public const double MaxMenuWidth = 460.0;
    public const double MinMenuHeight = 200.0;
    public const double MaxMenuHeight = 720.0;
    public const double MinFontSize = 11.0;
    public const double MaxFontSize = 18.0;

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        WriteIndented = true
    };

    private static readonly string ConfigPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "PdfReader",
        "context-menu.json");

    private static ContextMenuSettings? _cachedSettings;

    public static event EventHandler? ConfigChanged;

    public static ContextMenuSettings GetSettings()
    {
        _cachedSettings ??= LoadFromDisk();
        return _cachedSettings.Clone();
    }

    public static IReadOnlyList<ContextMenuItemConfig> GetItems() => GetSettings().Items;

    public static IReadOnlyList<(ContextMenuActionId Action, string DefaultLabel)> GetBuiltInCatalog() => new (ContextMenuActionId, string)[]
    {
        (ContextMenuActionId.CopyText, "Copy"),
        (ContextMenuActionId.HighlightSelection, "Highlight"),
        (ContextMenuActionId.QuickPen, "Draw with Pen"),
        (ContextMenuActionId.QuickShapes, "Shapes"),
        (ContextMenuActionId.AddTextHere, "Write text here"),
        (ContextMenuActionId.PasteImageHere, "Paste image here"),
        (ContextMenuActionId.AddNoteHere, "Add comment here"),
        (ContextMenuActionId.ZoomIn, "Zoom in"),
        (ContextMenuActionId.ZoomOut, "Zoom out"),
        (ContextMenuActionId.FitToWidth, "Fit to width"),
        (ContextMenuActionId.RotateClockwise, "Rotate clockwise"),
        (ContextMenuActionId.ReadAloudFromPage, "Read aloud from this page"),
        (ContextMenuActionId.PrintDocument, "Print...")
    };

    public static List<ContextMenuItemConfig> CreateDefaultItems() => new()
    {
        new() { Id = "copy", Action = ContextMenuActionId.CopyText, Label = "Copy", IsVisible = true },
        new() { Id = "highlight", Action = ContextMenuActionId.HighlightSelection, Label = "Highlight", IsVisible = true },
        new() { Id = "pen", Action = ContextMenuActionId.QuickPen, Label = "Draw with Pen", IsVisible = true },
        new() { Id = "shapes", Action = ContextMenuActionId.QuickShapes, Label = "Shapes", IsVisible = true },
        new() { Id = "addtext", Action = ContextMenuActionId.AddTextHere, Label = "Write text here", IsVisible = true },
        new() { Id = "pasteimage", Action = ContextMenuActionId.PasteImageHere, Label = "Paste image here", IsVisible = true },
        new() { Id = "addnote", Action = ContextMenuActionId.AddNoteHere, Label = "Add comment here", IsVisible = true },
        new() { Id = "zoomin", Action = ContextMenuActionId.ZoomIn, Label = "Zoom in", IsVisible = true },
        new() { Id = "zoomout", Action = ContextMenuActionId.ZoomOut, Label = "Zoom out", IsVisible = true },
        new() { Id = "fitwidth", Action = ContextMenuActionId.FitToWidth, Label = "Fit to width", IsVisible = false },
        new() { Id = "rotate", Action = ContextMenuActionId.RotateClockwise, Label = "Rotate clockwise", IsVisible = true },
        new() { Id = "readaloud", Action = ContextMenuActionId.ReadAloudFromPage, Label = "Read aloud from this page", IsVisible = true },
        new() { Id = "print", Action = ContextMenuActionId.PrintDocument, Label = "Print...", IsVisible = false }
    };

    public static ContextMenuSettings CreateDefaultSettings() => new()
    {
        MenuWidth = 256.0,
        MenuMaxHeight = 460.0,
        ItemFontSize = 13.0,
        Items = CreateDefaultItems()
    };

    public static void SaveSettings(ContextMenuSettings settings)
    {
        var clean = new ContextMenuSettings
        {
            MenuWidth = Math.Clamp(settings.MenuWidth, MinMenuWidth, MaxMenuWidth),
            MenuMaxHeight = Math.Clamp(settings.MenuMaxHeight, MinMenuHeight, MaxMenuHeight),
            ItemFontSize = Math.Clamp(settings.ItemFontSize, MinFontSize, MaxFontSize),
            Items = settings.Items
                .Where(i => !string.IsNullOrWhiteSpace(i.Label))
                .Select(i => i.Clone())
                .ToList()
        };

        _cachedSettings = clean;
        PersistToDisk(clean);
        ConfigChanged?.Invoke(null, EventArgs.Empty);
    }

    public static void SaveDimensions(double width, double maxHeight)
    {
        ContextMenuSettings current = GetSettings();
        current.MenuWidth = Math.Clamp(width, MinMenuWidth, MaxMenuWidth);
        current.MenuMaxHeight = Math.Clamp(maxHeight, MinMenuHeight, MaxMenuHeight);
        _cachedSettings = current;
        PersistToDisk(current);
    }

    public static void SaveItems(IEnumerable<ContextMenuItemConfig> items)
    {
        ContextMenuSettings current = GetSettings();
        current.Items = items.Select(i => i.Clone()).ToList();
        SaveSettings(current);
    }

    public static void ResetToDefaults() => SaveSettings(CreateDefaultSettings());

    private static void PersistToDisk(ContextMenuSettings settings)
    {
        try
        {
            string? dir = Path.GetDirectoryName(ConfigPath);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            File.WriteAllText(ConfigPath, JsonSerializer.Serialize(settings, JsonOptions));
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("ContextMenuConfigService.PersistToDisk", ex);
        }
    }

    private static ContextMenuSettings LoadFromDisk()
    {
        try
        {
            if (File.Exists(ConfigPath))
            {
                string json = File.ReadAllText(ConfigPath).Trim();
                if (json.StartsWith("{", StringComparison.Ordinal))
                {
                    ContextMenuSettings? loaded = JsonSerializer.Deserialize<ContextMenuSettings>(json, JsonOptions);
                    if (loaded is not null)
                    {
                        loaded.MenuWidth = Math.Clamp(loaded.MenuWidth, MinMenuWidth, MaxMenuWidth);
                        loaded.MenuMaxHeight = Math.Clamp(loaded.MenuMaxHeight, MinMenuHeight, MaxMenuHeight);
                        loaded.ItemFontSize = Math.Clamp(loaded.ItemFontSize, MinFontSize, MaxFontSize);
                        loaded.Items ??= new List<ContextMenuItemConfig>();
                        return loaded;
                    }
                }
                else if (json.StartsWith("[", StringComparison.Ordinal))
                {
                    // Legacy array format migration
                    List<ContextMenuItemConfig>? legacyItems = JsonSerializer.Deserialize<List<ContextMenuItemConfig>>(json, JsonOptions);
                    if (legacyItems is { Count: > 0 })
                    {
                        if (!legacyItems.Any(i => i.Action == ContextMenuActionId.PasteImageHere))
                        {
                            legacyItems.Insert(Math.Min(5, legacyItems.Count), new ContextMenuItemConfig
                            {
                                Id = "pasteimage",
                                Action = ContextMenuActionId.PasteImageHere,
                                Label = "Paste image here",
                                IsVisible = true
                            });
                        }

                        var migrated = CreateDefaultSettings();
                        migrated.Items = legacyItems;
                        return migrated;
                    }
                }
            }
        }
        catch
        {
            // Fall back to defaults on corrupted config
        }

        return CreateDefaultSettings();
    }
}
