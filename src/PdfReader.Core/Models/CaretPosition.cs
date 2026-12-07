namespace PdfReader.Core.Models;

public sealed record CaretPosition(
    int PageIndex,
    int CharIndex,
    PdfRect CharBounds,
    int? SelectionAnchorCharIndex = null);

public enum CaretMoveDirection
{
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd
}
