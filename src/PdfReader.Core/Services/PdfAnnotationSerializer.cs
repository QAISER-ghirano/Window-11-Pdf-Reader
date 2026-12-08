using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using System.Globalization;
using System.Runtime.InteropServices;

namespace PdfReader.Core.Services;

/// <summary>
/// Persists in-memory highlights, freehand ink strokes, free-text boxes, sticky notes,
/// interactive AcroForm values, and optional page rotations back to PDF via PDFium's write APIs.
/// </summary>
public static class PdfAnnotationSerializer
{
    public static async Task SaveDocumentAsync(
        PdfDocumentSession session,
        string destinationPath,
        IReadOnlyDictionary<int, List<PdfAnnotationModel>> pageAnnotations,
        IReadOnlyDictionary<int, List<PdfFormFieldModel>> pageFormFields,
        int userRotationDeltaDegrees,
        CancellationToken cancellationToken = default)
    {
        string? directory = Path.GetDirectoryName(destinationPath);
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }

        string tempPath = Path.Combine(
            directory ?? Path.GetTempPath(),
            $".pdfreader_{Guid.NewGuid():N}.tmp");

        try
        {
            await session.ExecuteAsync((doc, formHandle) =>
                SaveCore(doc, formHandle, session.PageCount, tempPath, pageAnnotations, pageFormFields, userRotationDeltaDegrees),
                PdfWorkPriority.High, cancellationToken);

            File.Move(tempPath, destinationPath, overwrite: true);

            byte[] savedBytes = await File.ReadAllBytesAsync(destinationPath, cancellationToken);
            await session.ExecuteAsync((_, _) =>
            {
                session.ReplaceBackingBytesAfterSave(savedBytes, destinationPath);
                return true;
            }, PdfWorkPriority.High, cancellationToken);
        }
        finally
        {
            if (File.Exists(tempPath))
            {
                try { File.Delete(tempPath); } catch { /* best-effort cleanup */ }
            }
        }
    }

    private static unsafe bool SaveCore(
        IntPtr doc,
        IntPtr formHandle,
        int pageCount,
        string tempPath,
        IReadOnlyDictionary<int, List<PdfAnnotationModel>> pageAnnotations,
        IReadOnlyDictionary<int, List<PdfFormFieldModel>> pageFormFields,
        int userRotationDeltaDegrees)
    {
        ApplyAllChangesToPdfiumDocument(
            doc,
            formHandle,
            pageCount,
            pageAnnotations,
            pageFormFields,
            userRotationDeltaDegrees);

        using var fs = new FileStream(tempPath, FileMode.Create, FileAccess.Write, FileShare.None);
        FpdfWriteBlockDelegate writeDelegate = (_, pData, size) =>
        {
            if (size == 0)
            {
                return 1;
            }

            byte[] chunk = new byte[size];
            Marshal.Copy(pData, chunk, 0, (int)size);
            fs.Write(chunk, 0, (int)size);
            return 1;
        };

        var writer = new FPDF_FILEWRITE
        {
            Version = 1,
            WriteBlock = Marshal.GetFunctionPointerForDelegate(writeDelegate)
        };

        int ok = PdfiumNative.FPDF_SaveAsCopy(doc, &writer, (uint)FpdfSaveFlags.NoIncremental);
        GC.KeepAlive(writeDelegate);

        if (ok == 0)
        {
            throw new IOException("PDFium FPDF_SaveAsCopy failed to serialize the PDF document.");
        }

        fs.Flush(flushToDisk: true);
        return true;
    }

    private static unsafe void ApplyAllChangesToPdfiumDocument(
        IntPtr doc,
        IntPtr formHandle,
        int pageCount,
        IReadOnlyDictionary<int, List<PdfAnnotationModel>> pageAnnotations,
        IReadOnlyDictionary<int, List<PdfFormFieldModel>> pageFormFields,
        int userRotationDeltaDegrees)
    {
        int rotDeltaSteps = PdfPageInfo.NormalizeDelta(userRotationDeltaDegrees) / 90;

        for (int pageIdx = 0; pageIdx < pageCount; pageIdx++)
        {
            pageAnnotations.TryGetValue(pageIdx, out List<PdfAnnotationModel>? annots);
            pageFormFields.TryGetValue(pageIdx, out List<PdfFormFieldModel>? fields);

            bool hasDirtyAnnots = annots is { Count: > 0 } && annots.Any(a => a.IsNew || a.IsModified || a.IsDeleted);
            bool hasDirtyFields = fields is { Count: > 0 } && fields.Any(f => f.IsDirty);

            if (!hasDirtyAnnots && !hasDirtyFields && rotDeltaSteps == 0)
            {
                continue;
            }

            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIdx);
            if (page == IntPtr.Zero)
            {
                continue;
            }

            try
            {
                if (formHandle != IntPtr.Zero)
                {
                    PdfiumNative.FORM_OnAfterLoadPage(page, formHandle);
                }

                if (hasDirtyFields && fields is not null && formHandle != IntPtr.Zero)
                {
                    ApplyFormFields(page, formHandle, fields);
                }

                if (hasDirtyAnnots && annots is not null)
                {
                    ApplyAnnotations(doc, page, formHandle, annots);
                }

                if (rotDeltaSteps != 0)
                {
                    int baseRot = PdfiumNative.FPDFPage_GetRotation(page);
                    PdfiumNative.FPDFPage_SetRotation(page, (baseRot + rotDeltaSteps) % 4);
                }

                PdfiumNative.FPDFPage_GenerateContent(page);
            }
            finally
            {
                if (formHandle != IntPtr.Zero)
                {
                    PdfiumNative.FORM_OnBeforeClosePage(page, formHandle);
                }
                PdfiumNative.FPDF_ClosePage(page);
            }
        }
    }

    private static unsafe void ApplyFormFields(IntPtr page, IntPtr formHandle, List<PdfFormFieldModel> fields)
    {
        foreach (PdfFormFieldModel field in fields)
        {
            if (!field.IsDirty || field.AnnotIndex < 0)
            {
                continue;
            }

            IntPtr annot = PdfiumNative.FPDFPage_GetAnnot(page, field.AnnotIndex);
            if (annot == IntPtr.Zero)
            {
                continue;
            }

            try
            {
                switch (field.FieldType)
                {
                    case PdfFormFieldType.TextField:
                    {
                        PdfiumNative.FORM_SetFocusedAnnot(formHandle, annot);
                        PdfiumNative.FORM_SelectAllText(formHandle, page);
                        PdfiumNative.FORM_ReplaceSelection(formHandle, page, field.Value ?? string.Empty);
                        PdfiumNative.FORM_ForceToKillFocus(formHandle);
                        PdfiumNative.FPDFAnnot_SetStringValue(annot, "V", field.Value ?? string.Empty);
                        break;
                    }

                    case PdfFormFieldType.CheckBox:
                    case PdfFormFieldType.RadioButton:
                    {
                        bool currentlyChecked = PdfiumNative.FPDFAnnot_IsChecked(formHandle, annot) != 0;
                        if (currentlyChecked != field.IsChecked)
                        {
                            double cx = (field.Bounds.Left + field.Bounds.Right) / 2.0;
                            double cy = (field.Bounds.Top + field.Bounds.Bottom) / 2.0;
                            PdfiumNative.FORM_OnLButtonDown(formHandle, page, 0, cx, cy);
                            PdfiumNative.FORM_OnLButtonUp(formHandle, page, 0, cx, cy);
                            PdfiumNative.FORM_ForceToKillFocus(formHandle);
                        }

                        string stateValue = field.IsChecked ? field.ExportValue : "Off";
                        PdfiumNative.FPDFAnnot_SetStringValue(annot, "V", stateValue);
                        PdfiumNative.FPDFAnnot_SetStringValue(annot, "AS", stateValue);
                        break;
                    }

                    case PdfFormFieldType.ComboBox:
                    case PdfFormFieldType.ListBox:
                    {
                        if (field.SelectedOptionIndex >= 0)
                        {
                            PdfiumNative.FORM_SetFocusedAnnot(formHandle, annot);
                            PdfiumNative.FORM_SetIndexSelected(formHandle, page, field.SelectedOptionIndex, 1);
                            PdfiumNative.FORM_ForceToKillFocus(formHandle);
                        }
                        if (!string.IsNullOrEmpty(field.Value))
                        {
                            PdfiumNative.FPDFAnnot_SetStringValue(annot, "V", field.Value);
                        }
                        break;
                    }
                }
            }
            finally
            {
                PdfiumNative.FPDFPage_CloseAnnot(annot);
            }
        }
    }

    private static unsafe void ApplyAnnotations(IntPtr doc, IntPtr page, IntPtr formHandle, List<PdfAnnotationModel> annots)
    {
        // Remove deleted (or modified existing annotations that we recreate cleanly) in descending index order
        var toRemove = annots
            .Where(a => a.NativeAnnotIndex >= 0 && (a.IsDeleted || a.IsModified))
            .OrderByDescending(a => a.NativeAnnotIndex)
            .ToList();

        foreach (PdfAnnotationModel model in toRemove)
        {
            PdfiumNative.FPDFPage_RemoveAnnot(page, model.NativeAnnotIndex);
            if (model.IsModified && !model.IsDeleted)
            {
                model.NativeAnnotIndex = -1;
                model.IsNew = true;
            }
        }

        // Create all new (and recreated modified) non-deleted annotations
        foreach (PdfAnnotationModel model in annots.Where(a => !a.IsDeleted && a.IsNew))
        {
            switch (model)
            {
                case HighlightAnnotationModel highlight:
                    CreateHighlightAnnot(page, highlight);
                    break;
                case InkAnnotationModel ink:
                    CreateInkAnnot(page, ink);
                    break;
                case FreeTextAnnotationModel freeText:
                    CreateFreeTextAnnot(page, formHandle, freeText);
                    break;
                case StickyNoteAnnotationModel note:
                    CreateStickyNoteAnnot(page, note);
                    break;
                case ShapeAnnotationModel shape:
                    CreateShapeAnnot(page, shape);
                    break;
                case ImageAnnotationModel image:
                    CreateImageAnnot(doc, page, image);
                    break;
            }
        }
    }

    private static unsafe void CreateHighlightAnnot(IntPtr page, HighlightAnnotationModel model)
    {
        if (model.QuadRects.Count == 0)
        {
            return;
        }

        IntPtr annot = PdfiumNative.FPDFPage_CreateAnnot(page, (int)FpdfAnnotSubtype.Highlight);
        if (annot == IntPtr.Zero)
        {
            return;
        }

        try
        {
            byte alpha = (byte)Math.Clamp(Math.Round(model.Opacity * 255.0), 30, 240);
            PdfiumNative.FPDFAnnot_SetColor(annot, (int)FpdfAnnotColorType.Color, model.Color.R, model.Color.G, model.Color.B, alpha);

            foreach (PdfRect q in model.QuadRects)
            {
                PdfRect nq = q.Normalized();
                var qp = new FS_QUADPOINTSF
                {
                    X1 = (float)nq.MinX,
                    Y1 = (float)nq.MaxY,
                    X2 = (float)nq.MaxX,
                    Y2 = (float)nq.MaxY,
                    X3 = (float)nq.MinX,
                    Y3 = (float)nq.MinY,
                    X4 = (float)nq.MaxX,
                    Y4 = (float)nq.MinY
                };
                PdfiumNative.FPDFAnnot_AppendAttachmentPoints(annot, &qp);
            }

            PdfRect bbox = model.GetBoundingBox();
            var rect = new FS_RECTF
            {
                Left = (float)bbox.MinX,
                Top = (float)bbox.MaxY,
                Right = (float)bbox.MaxX,
                Bottom = (float)bbox.MinY
            };
            PdfiumNative.FPDFAnnot_SetRect(annot, &rect);

            if (!string.IsNullOrEmpty(model.LinkedComment))
            {
                PdfiumNative.FPDFAnnot_SetStringValue(annot, "Contents", model.LinkedComment);
            }
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "T", model.Author);
            PdfiumNative.FPDFAnnot_SetFlags(annot, (int)FpdfAnnotFlags.Print);
        }
        finally
        {
            PdfiumNative.FPDFPage_CloseAnnot(annot);
        }
    }

    private static unsafe void CreateInkAnnot(IntPtr page, InkAnnotationModel model)
    {
        if (model.Strokes.Count == 0)
        {
            return;
        }

        IntPtr annot = PdfiumNative.FPDFPage_CreateAnnot(page, (int)FpdfAnnotSubtype.Ink);
        if (annot == IntPtr.Zero)
        {
            return;
        }

        try
        {
            PdfiumNative.FPDFAnnot_SetColor(annot, (int)FpdfAnnotColorType.Color, model.Color.R, model.Color.G, model.Color.B, model.Color.A);
            PdfiumNative.FPDFAnnot_SetBorder(annot, 0f, 0f, (float)Math.Max(0.5, model.StrokeWidth));

            foreach (List<InkStrokePoint> stroke in model.Strokes)
            {
                if (stroke.Count == 0)
                {
                    continue;
                }

                var pts = new FS_POINTF[stroke.Count];
                for (int i = 0; i < stroke.Count; i++)
                {
                    pts[i] = new FS_POINTF { X = (float)stroke[i].X, Y = (float)stroke[i].Y };
                }

                fixed (FS_POINTF* ptPtr = pts)
                {
                    PdfiumNative.FPDFAnnot_AddInkStroke(annot, ptPtr, (nuint)pts.Length);
                }
            }

            PdfRect bbox = model.GetBoundingBox();
            var rect = new FS_RECTF
            {
                Left = (float)bbox.MinX,
                Top = (float)bbox.MaxY,
                Right = (float)bbox.MaxX,
                Bottom = (float)bbox.MinY
            };
            PdfiumNative.FPDFAnnot_SetRect(annot, &rect);
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "T", model.Author);
            PdfiumNative.FPDFAnnot_SetFlags(annot, (int)FpdfAnnotFlags.Print);
        }
        finally
        {
            PdfiumNative.FPDFPage_CloseAnnot(annot);
        }
    }

    private static unsafe void CreateFreeTextAnnot(IntPtr page, IntPtr formHandle, FreeTextAnnotationModel model)
    {
        IntPtr annot = PdfiumNative.FPDFPage_CreateAnnot(page, (int)FpdfAnnotSubtype.FreeText);
        if (annot == IntPtr.Zero)
        {
            return;
        }

        try
        {
            PdfRect bbox = model.Bounds.Normalized();
            var rect = new FS_RECTF
            {
                Left = (float)bbox.MinX,
                Top = (float)bbox.MaxY,
                Right = (float)bbox.MaxX,
                Bottom = (float)bbox.MinY
            };
            PdfiumNative.FPDFAnnot_SetRect(annot, &rect);
            PdfiumNative.FPDFAnnot_SetBorder(annot, 0f, 0f, 0f);
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "Contents", model.Text ?? string.Empty);

            string da = string.Create(
                CultureInfo.InvariantCulture,
                $"/Helv {model.FontSize:0.#} Tf {model.TextColor.R / 255.0:0.###} {model.TextColor.G / 255.0:0.###} {model.TextColor.B / 255.0:0.###} rg");
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "DA", da);

            if (formHandle != IntPtr.Zero)
            {
                PdfiumNative.FPDFAnnot_SetFontColor(formHandle, annot, model.TextColor.R, model.TextColor.G, model.TextColor.B);
            }

            PdfiumNative.FPDFAnnot_SetStringValue(annot, "T", model.Author);
            PdfiumNative.FPDFAnnot_SetFlags(annot, (int)FpdfAnnotFlags.Print);
        }
        finally
        {
            PdfiumNative.FPDFPage_CloseAnnot(annot);
        }
    }

    private static unsafe void CreateStickyNoteAnnot(IntPtr page, StickyNoteAnnotationModel model)
    {
        IntPtr annot = PdfiumNative.FPDFPage_CreateAnnot(page, (int)FpdfAnnotSubtype.Text);
        if (annot == IntPtr.Zero)
        {
            return;
        }

        try
        {
            var rect = new FS_RECTF
            {
                Left = (float)(model.X - 10),
                Top = (float)(model.Y + 10),
                Right = (float)(model.X + 10),
                Bottom = (float)(model.Y - 10)
            };
            PdfiumNative.FPDFAnnot_SetRect(annot, &rect);
            PdfiumNative.FPDFAnnot_SetColor(annot, (int)FpdfAnnotColorType.Color, model.Color.R, model.Color.G, model.Color.B, 255);
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "Contents", model.Text ?? string.Empty);
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "Name", "Comment");
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "T", model.Author);
            PdfiumNative.FPDFAnnot_SetFlags(annot, (int)FpdfAnnotFlags.Print);
        }
        finally
        {
            PdfiumNative.FPDFPage_CloseAnnot(annot);
        }
    }

    private static unsafe void CreateShapeAnnot(IntPtr page, ShapeAnnotationModel model)
    {
        byte strokeAlpha = (byte)Math.Clamp(Math.Round(model.Opacity * model.StrokeColor.A), 25, 255);

        if (model.Kind == PdfShapeKind.Arrow)
        {
            IntPtr annot = PdfiumNative.FPDFPage_CreateAnnot(page, (int)FpdfAnnotSubtype.Ink);
            if (annot == IntPtr.Zero)
            {
                return;
            }

            try
            {
                PdfiumNative.FPDFAnnot_SetColor(annot, (int)FpdfAnnotColorType.Color, model.StrokeColor.R, model.StrokeColor.G, model.StrokeColor.B, strokeAlpha);
                PdfiumNative.FPDFAnnot_SetBorder(annot, 0f, 0f, (float)Math.Max(0.75, model.StrokeWidth));

                var shaft = new FS_POINTF[]
                {
                    new() { X = (float)model.StartPoint.X, Y = (float)model.StartPoint.Y },
                    new() { X = (float)model.EndPoint.X, Y = (float)model.EndPoint.Y }
                };
                fixed (FS_POINTF* sp = shaft)
                {
                    PdfiumNative.FPDFAnnot_AddInkStroke(annot, sp, (nuint)shaft.Length);
                }

                (PdfPoint wingL, PdfPoint wingR) = ShapeAnnotationModel.BuildArrowHeadPoints(model.StartPoint, model.EndPoint, model.StrokeWidth);
                var head = new FS_POINTF[]
                {
                    new() { X = (float)wingL.X, Y = (float)wingL.Y },
                    new() { X = (float)model.EndPoint.X, Y = (float)model.EndPoint.Y },
                    new() { X = (float)wingR.X, Y = (float)wingR.Y }
                };
                fixed (FS_POINTF* hp = head)
                {
                    PdfiumNative.FPDFAnnot_AddInkStroke(annot, hp, (nuint)head.Length);
                }

                PdfRect bbox = model.GetBoundingBox();
                var rect = new FS_RECTF
                {
                    Left = (float)bbox.MinX,
                    Top = (float)bbox.MaxY,
                    Right = (float)bbox.MaxX,
                    Bottom = (float)bbox.MinY
                };
                PdfiumNative.FPDFAnnot_SetRect(annot, &rect);
                PdfiumNative.FPDFAnnot_SetStringValue(annot, "Subj", "Arrow");
                PdfiumNative.FPDFAnnot_SetStringValue(
                    annot,
                    "Contents",
                    string.Create(CultureInfo.InvariantCulture, $"{model.StartPoint.X:0.##},{model.StartPoint.Y:0.##},{model.EndPoint.X:0.##},{model.EndPoint.Y:0.##}"));
                PdfiumNative.FPDFAnnot_SetStringValue(annot, "T", model.Author);
                PdfiumNative.FPDFAnnot_SetFlags(annot, (int)FpdfAnnotFlags.Print);
            }
            finally
            {
                PdfiumNative.FPDFPage_CloseAnnot(annot);
            }
            return;
        }

        FpdfAnnotSubtype subtype = model.Kind == PdfShapeKind.Ellipse
            ? FpdfAnnotSubtype.Circle
            : FpdfAnnotSubtype.Square;

        IntPtr shapeAnnot = PdfiumNative.FPDFPage_CreateAnnot(page, (int)subtype);
        if (shapeAnnot == IntPtr.Zero)
        {
            return;
        }

        try
        {
            PdfRect bounds = model.ShapeBounds;
            var rect = new FS_RECTF
            {
                Left = (float)bounds.MinX,
                Top = (float)bounds.MaxY,
                Right = (float)bounds.MaxX,
                Bottom = (float)bounds.MinY
            };
            PdfiumNative.FPDFAnnot_SetRect(shapeAnnot, &rect);

            if (model.FillColor is { A: > 0 } fill)
            {
                double t = fill.A / 255.0;
                byte fr = (byte)Math.Clamp(Math.Round(255.0 * (1.0 - t) + fill.R * t), 0, 255);
                byte fg = (byte)Math.Clamp(Math.Round(255.0 * (1.0 - t) + fill.G * t), 0, 255);
                byte fb = (byte)Math.Clamp(Math.Round(255.0 * (1.0 - t) + fill.B * t), 0, 255);
                PdfiumNative.FPDFAnnot_SetColor(shapeAnnot, (int)FpdfAnnotColorType.InteriorColor, fr, fg, fb, strokeAlpha);
            }

            PdfiumNative.FPDFAnnot_SetColor(shapeAnnot, (int)FpdfAnnotColorType.Color, model.StrokeColor.R, model.StrokeColor.G, model.StrokeColor.B, strokeAlpha);
            PdfiumNative.FPDFAnnot_SetBorder(shapeAnnot, 0f, 0f, (float)Math.Max(0.75, model.StrokeWidth));
            PdfiumNative.FPDFAnnot_SetStringValue(shapeAnnot, "Subj", model.Kind == PdfShapeKind.Ellipse ? "Circle" : "Rectangle");
            PdfiumNative.FPDFAnnot_SetStringValue(shapeAnnot, "T", model.Author);
            PdfiumNative.FPDFAnnot_SetFlags(shapeAnnot, (int)FpdfAnnotFlags.Print);
        }
        finally
        {
            PdfiumNative.FPDFPage_CloseAnnot(shapeAnnot);
        }
    }

    private static unsafe void CreateImageAnnot(IntPtr doc, IntPtr page, ImageAnnotationModel model)
    {
        if (model.PixelWidth <= 0 || model.PixelHeight <= 0 ||
            model.BgraPixels.Length < model.PixelWidth * model.PixelHeight * 4)
        {
            return;
        }

        IntPtr annot = PdfiumNative.FPDFPage_CreateAnnot(page, (int)FpdfAnnotSubtype.Stamp);
        if (annot == IntPtr.Zero)
        {
            return;
        }

        try
        {
            PdfRect b = model.Bounds.Normalized();
            if (b.Width < 1 || b.Height < 1)
            {
                return;
            }

            var rect = new FS_RECTF
            {
                Left = (float)b.MinX,
                Top = (float)b.MaxY,
                Right = (float)b.MaxX,
                Bottom = (float)b.MinY
            };
            PdfiumNative.FPDFAnnot_SetRect(annot, &rect);

            // Convert premultiplied BGRA8 -> straight BGRA8 for PDFium's image encoder
            int byteLen = model.PixelWidth * model.PixelHeight * 4;
            byte[] straightBgra = new byte[byteLen];
            for (int i = 0; i < byteLen; i += 4)
            {
                byte a = model.BgraPixels[i + 3];
                if (a == 255)
                {
                    straightBgra[i] = model.BgraPixels[i];
                    straightBgra[i + 1] = model.BgraPixels[i + 1];
                    straightBgra[i + 2] = model.BgraPixels[i + 2];
                    straightBgra[i + 3] = 255;
                }
                else if (a == 0)
                {
                    straightBgra[i] = 0;
                    straightBgra[i + 1] = 0;
                    straightBgra[i + 2] = 0;
                    straightBgra[i + 3] = 0;
                }
                else
                {
                    straightBgra[i] = (byte)Math.Min(255, (model.BgraPixels[i] * 255 + (a / 2)) / a);
                    straightBgra[i + 1] = (byte)Math.Min(255, (model.BgraPixels[i + 1] * 255 + (a / 2)) / a);
                    straightBgra[i + 2] = (byte)Math.Min(255, (model.BgraPixels[i + 2] * 255 + (a / 2)) / a);
                    straightBgra[i + 3] = a;
                }
            }

            IntPtr imageObj = PdfiumNative.FPDFPageObj_NewImageObj(doc);
            if (imageObj == IntPtr.Zero)
            {
                return;
            }

            int stride = model.PixelWidth * 4;
            fixed (byte* pixelPtr = straightBgra)
            {
                IntPtr bitmap = PdfiumNative.FPDFBitmap_CreateEx(
                    model.PixelWidth,
                    model.PixelHeight,
                    (int)FpdfBitmapFormat.Bgra,
                    (IntPtr)pixelPtr,
                    stride);

                if (bitmap == IntPtr.Zero)
                {
                    return;
                }

                try
                {
                    IntPtr localPage = page;
                    PdfiumNative.FPDFImageObj_SetBitmap(&localPage, 1, imageObj, bitmap);
                    PdfiumNative.FPDFImageObj_SetMatrix(imageObj, b.Width, 0, 0, b.Height, b.MinX, b.MinY);
                    PdfiumNative.FPDFAnnot_AppendObject(annot, imageObj);
                }
                finally
                {
                    PdfiumNative.FPDFBitmap_Destroy(bitmap);
                }
            }

            PdfiumNative.FPDFAnnot_SetStringValue(annot, "Subj", "Image");
            PdfiumNative.FPDFAnnot_SetStringValue(annot, "T", model.Author);
            PdfiumNative.FPDFAnnot_SetFlags(annot, (int)FpdfAnnotFlags.Print);
        }
        finally
        {
            PdfiumNative.FPDFPage_CloseAnnot(annot);
        }
    }
}
