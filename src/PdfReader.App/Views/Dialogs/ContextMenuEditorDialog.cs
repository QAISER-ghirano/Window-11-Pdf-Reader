using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using PdfReader.App.Services;

namespace PdfReader.App.Views.Dialogs;

/// <summary>
/// Interactive Windows 11 Fluent dialog allowing users to resize the PDF context menu,
/// edit labels &amp; stamp text, show/hide, reorder, remove any item, and add built-in
/// actions or custom quick-text stamps.
/// </summary>
public static class ContextMenuEditorDialog
{
    public static async Task ShowAsync(XamlRoot xamlRoot)
    {
        ContextMenuSettings working = ContextMenuConfigService.GetSettings();
        var listPanel = new StackPanel { Spacing = 6 };

        void RebuildRows()
        {
            listPanel.Children.Clear();

            if (working.Items.Count == 0)
            {
                listPanel.Children.Add(new TextBlock
                {
                    Text = "No items in the menu. Add a built-in action or custom stamp below.",
                    Opacity = 0.7,
                    Margin = new Thickness(6, 12, 6, 12)
                });
                return;
            }

            for (int i = 0; i < working.Items.Count; i++)
            {
                int index = i;
                ContextMenuItemConfig item = working.Items[index];

                var row = new Grid
                {
                    ColumnSpacing = 6,
                    Padding = new Thickness(4, 2, 4, 2)
                };
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

                var check = new CheckBox
                {
                    IsChecked = item.IsVisible,
                    MinWidth = 28,
                    VerticalAlignment = VerticalAlignment.Center
                };
                ToolTipService.SetToolTip(check, "Show or hide in context menu");
                check.Checked += (_, _) => item.IsVisible = true;
                check.Unchecked += (_, _) => item.IsVisible = false;

                FrameworkElement editorCell;
                if (item.Action == ContextMenuActionId.CustomTextStamp)
                {
                    var stack = new Grid { ColumnSpacing = 6 };
                    stack.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                    stack.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

                    var labelBox = new TextBox
                    {
                        Text = item.Label,
                        PlaceholderText = "Menu label",
                        VerticalAlignment = VerticalAlignment.Center
                    };
                    labelBox.TextChanged += (_, _) => item.Label = labelBox.Text;

                    var stampBox = new TextBox
                    {
                        Text = item.CustomText ?? string.Empty,
                        PlaceholderText = "Inserted text",
                        VerticalAlignment = VerticalAlignment.Center
                    };
                    stampBox.TextChanged += (_, _) => item.CustomText = stampBox.Text;

                    Grid.SetColumn(labelBox, 0);
                    Grid.SetColumn(stampBox, 1);
                    stack.Children.Add(labelBox);
                    stack.Children.Add(stampBox);
                    editorCell = stack;
                }
                else
                {
                    var labelBox = new TextBox
                    {
                        Text = item.Label,
                        PlaceholderText = "Menu item label",
                        VerticalAlignment = VerticalAlignment.Center
                    };
                    labelBox.TextChanged += (_, _) => item.Label = labelBox.Text;
                    editorCell = labelBox;
                }

                var upBtn = new Button
                {
                    Content = new FontIcon { Glyph = "\uE70E", FontSize = 11 },
                    Padding = new Thickness(6, 4, 6, 4),
                    IsEnabled = index > 0,
                    VerticalAlignment = VerticalAlignment.Center
                };
                ToolTipService.SetToolTip(upBtn, "Move up");
                upBtn.Click += (_, _) =>
                {
                    if (index <= 0) return;
                    (working.Items[index - 1], working.Items[index]) = (working.Items[index], working.Items[index - 1]);
                    RebuildRows();
                };

                var downBtn = new Button
                {
                    Content = new FontIcon { Glyph = "\uE70D", FontSize = 11 },
                    Padding = new Thickness(6, 4, 6, 4),
                    IsEnabled = index < working.Items.Count - 1,
                    VerticalAlignment = VerticalAlignment.Center
                };
                ToolTipService.SetToolTip(downBtn, "Move down");
                downBtn.Click += (_, _) =>
                {
                    if (index >= working.Items.Count - 1) return;
                    (working.Items[index + 1], working.Items[index]) = (working.Items[index], working.Items[index + 1]);
                    RebuildRows();
                };

                var delBtn = new Button
                {
                    Content = new FontIcon { Glyph = "\uE74D", FontSize = 11 },
                    Padding = new Thickness(6, 4, 6, 4),
                    VerticalAlignment = VerticalAlignment.Center
                };
                ToolTipService.SetToolTip(delBtn, "Remove from context menu");
                delBtn.Click += (_, _) =>
                {
                    working.Items.RemoveAt(index);
                    RebuildRows();
                };

                Grid.SetColumn(check, 0);
                Grid.SetColumn(editorCell, 1);
                Grid.SetColumn(upBtn, 2);
                Grid.SetColumn(downBtn, 3);
                Grid.SetColumn(delBtn, 4);
                row.Children.Add(check);
                row.Children.Add(editorCell);
                row.Children.Add(upBtn);
                row.Children.Add(downBtn);
                row.Children.Add(delBtn);

                listPanel.Children.Add(row);
            }
        }

        RebuildRows();

        var scroll = new ScrollViewer
        {
            MaxHeight = 250,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = listPanel
        };

        // Menu dimensions & text scale controls (also resizable live via corner grip on right-click menu)
        var sizeGrid = new Grid { ColumnSpacing = 12 };
        sizeGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        sizeGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        sizeGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var widthSlider = new Slider
        {
            Header = $"Width ({Math.Round(working.MenuWidth)} px)",
            Minimum = ContextMenuConfigService.MinMenuWidth,
            Maximum = ContextMenuConfigService.MaxMenuWidth,
            StepFrequency = 8,
            Value = working.MenuWidth
        };
        widthSlider.ValueChanged += (_, e) =>
        {
            working.MenuWidth = e.NewValue;
            widthSlider.Header = $"Width ({Math.Round(e.NewValue)} px)";
        };

        var heightSlider = new Slider
        {
            Header = $"Max height ({Math.Round(working.MenuMaxHeight)} px)",
            Minimum = ContextMenuConfigService.MinMenuHeight,
            Maximum = ContextMenuConfigService.MaxMenuHeight,
            StepFrequency = 10,
            Value = working.MenuMaxHeight
        };
        heightSlider.ValueChanged += (_, e) =>
        {
            working.MenuMaxHeight = e.NewValue;
            heightSlider.Header = $"Max height ({Math.Round(e.NewValue)} px)";
        };

        var fontSlider = new Slider
        {
            Header = $"Text size ({working.ItemFontSize:0.#} pt)",
            Minimum = ContextMenuConfigService.MinFontSize,
            Maximum = ContextMenuConfigService.MaxFontSize,
            StepFrequency = 0.5,
            Value = working.ItemFontSize
        };
        fontSlider.ValueChanged += (_, e) =>
        {
            working.ItemFontSize = e.NewValue;
            fontSlider.Header = $"Text size ({e.NewValue:0.#} pt)";
        };

        Grid.SetColumn(widthSlider, 0);
        Grid.SetColumn(heightSlider, 1);
        Grid.SetColumn(fontSlider, 2);
        sizeGrid.Children.Add(widthSlider);
        sizeGrid.Children.Add(heightSlider);
        sizeGrid.Children.Add(fontSlider);

        // Add any built-in action back into the menu
        IReadOnlyList<(ContextMenuActionId Action, string DefaultLabel)> builtIns = ContextMenuConfigService.GetBuiltInCatalog();
        var actionCombo = new ComboBox
        {
            PlaceholderText = "Choose built-in action...",
            HorizontalAlignment = HorizontalAlignment.Stretch,
            ItemsSource = builtIns.Select(b => b.DefaultLabel).ToList(),
            SelectedIndex = 0
        };
        var addBuiltInBtn = new Button { Content = "Add action" };
        addBuiltInBtn.Click += (_, _) =>
        {
            int idx = actionCombo.SelectedIndex;
            if (idx < 0 || idx >= builtIns.Count) return;
            (ContextMenuActionId act, string defLabel) = builtIns[idx];
            working.Items.Add(new ContextMenuItemConfig
            {
                Action = act,
                Label = defLabel,
                IsVisible = true
            });
            RebuildRows();
        };

        var addBuiltInRow = new Grid { ColumnSpacing = 8 };
        addBuiltInRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        addBuiltInRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(actionCombo, 0);
        Grid.SetColumn(addBuiltInBtn, 1);
        addBuiltInRow.Children.Add(actionCombo);
        addBuiltInRow.Children.Add(addBuiltInBtn);

        // Add custom Quick-Text Stamp section
        var newLabelBox = new TextBox { PlaceholderText = "Menu label (e.g. Stamp Approved)" };
        var newTextBox = new TextBox { PlaceholderText = "Text to insert (e.g. APPROVED)" };
        var addCustomBtn = new Button { Content = "Add stamp" };
        addCustomBtn.Click += (_, _) =>
        {
            string label = newLabelBox.Text.Trim();
            string stampText = newTextBox.Text.Trim();
            if (string.IsNullOrWhiteSpace(label) && string.IsNullOrWhiteSpace(stampText))
            {
                return;
            }
            if (string.IsNullOrWhiteSpace(label)) label = $"Insert \"{stampText}\"";
            if (string.IsNullOrWhiteSpace(stampText)) stampText = label;

            working.Items.Add(new ContextMenuItemConfig
            {
                Action = ContextMenuActionId.CustomTextStamp,
                Label = label,
                CustomText = stampText,
                IsVisible = true
            });
            newLabelBox.Text = string.Empty;
            newTextBox.Text = string.Empty;
            RebuildRows();
        };

        var addCustomRow = new Grid { ColumnSpacing = 6 };
        addCustomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        addCustomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        addCustomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(newLabelBox, 0);
        Grid.SetColumn(newTextBox, 1);
        Grid.SetColumn(addCustomBtn, 2);
        addCustomRow.Children.Add(newLabelBox);
        addCustomRow.Children.Add(newTextBox);
        addCustomRow.Children.Add(addCustomBtn);

        var root = new StackPanel { Spacing = 10, MinWidth = 500 };
        root.Children.Add(new TextBlock
        {
            Text = "Resize the right-click menu (or drag its bottom-right corner live), edit labels, reorder, remove any item, or add built-in & custom items:",
            TextWrapping = TextWrapping.Wrap,
            Opacity = 0.85
        });
        root.Children.Add(sizeGrid);
        root.Children.Add(scroll);
        root.Children.Add(new TextBlock
        {
            Text = "Add built-in action",
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            Margin = new Thickness(0, 4, 0, 0)
        });
        root.Children.Add(addBuiltInRow);
        root.Children.Add(new TextBlock
        {
            Text = "Add custom quick-text stamp",
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            Margin = new Thickness(0, 4, 0, 0)
        });
        root.Children.Add(addCustomRow);

        var dialog = new ContentDialog
        {
            Title = "Customize & Resize Context Menu",
            Content = root,
            PrimaryButtonText = "Save",
            SecondaryButtonText = "Reset defaults",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = xamlRoot
        };

        ContentDialogResult result = await dialog.ShowAsync();
        if (result == ContentDialogResult.Primary)
        {
            ContextMenuConfigService.SaveSettings(working);
        }
        else if (result == ContentDialogResult.Secondary)
        {
            ContextMenuConfigService.ResetToDefaults();
        }
    }
}
