using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using PdfReader.App.Services;

namespace PdfReader.App.Views.Dialogs;

/// <summary>
/// Interactive Windows 11 Fluent dialog allowing users to show/hide, rename, reorder,
/// and add custom quick-text stamp actions to the PDF page right-click context menu.
/// </summary>
public static class ContextMenuEditorDialog
{
    public static async Task ShowAsync(XamlRoot xamlRoot)
    {
        List<ContextMenuItemConfig> workingItems = ContextMenuConfigService.GetItems().ToList();
        var listPanel = new StackPanel { Spacing = 6 };

        void RebuildRows()
        {
            listPanel.Children.Clear();

            for (int i = 0; i < workingItems.Count; i++)
            {
                int index = i;
                ContextMenuItemConfig item = workingItems[index];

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
                ToolTipService.SetToolTip(check, "Show in right-click menu");
                check.Checked += (_, _) => item.IsVisible = true;
                check.Unchecked += (_, _) => item.IsVisible = false;

                var labelBox = new TextBox
                {
                    Text = item.Label,
                    PlaceholderText = "Menu item label",
                    VerticalAlignment = VerticalAlignment.Center
                };
                labelBox.TextChanged += (_, _) => item.Label = labelBox.Text;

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
                    (workingItems[index - 1], workingItems[index]) = (workingItems[index], workingItems[index - 1]);
                    RebuildRows();
                };

                var downBtn = new Button
                {
                    Content = new FontIcon { Glyph = "\uE70D", FontSize = 11 },
                    Padding = new Thickness(6, 4, 6, 4),
                    IsEnabled = index < workingItems.Count - 1,
                    VerticalAlignment = VerticalAlignment.Center
                };
                ToolTipService.SetToolTip(downBtn, "Move down");
                downBtn.Click += (_, _) =>
                {
                    if (index >= workingItems.Count - 1) return;
                    (workingItems[index + 1], workingItems[index]) = (workingItems[index], workingItems[index + 1]);
                    RebuildRows();
                };

                Grid.SetColumn(check, 0);
                Grid.SetColumn(labelBox, 1);
                Grid.SetColumn(upBtn, 2);
                Grid.SetColumn(downBtn, 3);
                row.Children.Add(check);
                row.Children.Add(labelBox);
                row.Children.Add(upBtn);
                row.Children.Add(downBtn);

                if (item.Action == ContextMenuActionId.CustomTextStamp)
                {
                    var delBtn = new Button
                    {
                        Content = new FontIcon { Glyph = "\uE74D", FontSize = 11 },
                        Padding = new Thickness(6, 4, 6, 4),
                        VerticalAlignment = VerticalAlignment.Center
                    };
                    ToolTipService.SetToolTip(delBtn, "Remove custom action");
                    delBtn.Click += (_, _) =>
                    {
                        workingItems.RemoveAt(index);
                        RebuildRows();
                    };
                    Grid.SetColumn(delBtn, 4);
                    row.Children.Add(delBtn);
                }

                listPanel.Children.Add(row);
            }
        }

        RebuildRows();

        var scroll = new ScrollViewer
        {
            MaxHeight = 320,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = listPanel
        };

        // Add custom Quick-Text Stamp section
        var newLabelBox = new TextBox { PlaceholderText = "Menu label (e.g. Stamp Approved)", Width = 200 };
        var newTextBox = new TextBox { PlaceholderText = "Text to insert (e.g. APPROVED)", Width = 190 };
        var addCustomBtn = new Button
        {
            Content = "Add",
            VerticalAlignment = VerticalAlignment.Bottom
        };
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

            workingItems.Add(new ContextMenuItemConfig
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

        var addRow = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 6
        };
        addRow.Children.Add(newLabelBox);
        addRow.Children.Add(newTextBox);
        addRow.Children.Add(addCustomBtn);

        var root = new StackPanel { Spacing = 10, MinWidth = 460 };
        root.Children.Add(new TextBlock
        {
            Text = "Check items to show, rename labels, reorder with arrows, or add custom quick-text stamps:",
            TextWrapping = TextWrapping.Wrap,
            Opacity = 0.85
        });
        root.Children.Add(scroll);
        root.Children.Add(new TextBlock
        {
            Text = "Add custom quick-text menu item",
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            Margin = new Thickness(0, 6, 0, 0)
        });
        root.Children.Add(addRow);

        var dialog = new ContentDialog
        {
            Title = "Customize Context Menu",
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
            ContextMenuConfigService.SaveItems(workingItems);
        }
        else if (result == ContentDialogResult.Secondary)
        {
            ContextMenuConfigService.ResetToDefaults();
        }
    }
}
