namespace PdfReader.Core.Services;

public interface IUndoableAction
{
    string Description { get; }
    void Execute();
    void Undo();
}

public sealed class DelegateUndoAction : IUndoableAction
{
    private readonly Action _execute;
    private readonly Action _undo;

    public DelegateUndoAction(string description, Action execute, Action undo)
    {
        Description = description;
        _execute = execute;
        _undo = undo;
    }

    public string Description { get; }
    public void Execute() => _execute();
    public void Undo() => _undo();
}

public sealed class UndoRedoManager
{
    private readonly Stack<IUndoableAction> _undoStack = new();
    private readonly Stack<IUndoableAction> _redoStack = new();

    public event EventHandler? StateChanged;

    public bool CanUndo => _undoStack.Count > 0;
    public bool CanRedo => _redoStack.Count > 0;

    public string? NextUndoDescription => _undoStack.TryPeek(out var action) ? action.Description : null;
    public string? NextRedoDescription => _redoStack.TryPeek(out var action) ? action.Description : null;

    public void RecordAndExecute(IUndoableAction action)
    {
        action.Execute();
        _undoStack.Push(action);
        _redoStack.Clear();
        StateChanged?.Invoke(this, EventArgs.Empty);
    }

    public void RecordAlreadyExecuted(IUndoableAction action)
    {
        _undoStack.Push(action);
        _redoStack.Clear();
        StateChanged?.Invoke(this, EventArgs.Empty);
    }

    public bool Undo()
    {
        if (!_undoStack.TryPop(out var action))
        {
            return false;
        }

        action.Undo();
        _redoStack.Push(action);
        StateChanged?.Invoke(this, EventArgs.Empty);
        return true;
    }

    public bool Redo()
    {
        if (!_redoStack.TryPop(out var action))
        {
            return false;
        }

        action.Execute();
        _undoStack.Push(action);
        StateChanged?.Invoke(this, EventArgs.Empty);
        return true;
    }

    public void Clear()
    {
        _undoStack.Clear();
        _redoStack.Clear();
        StateChanged?.Invoke(this, EventArgs.Empty);
    }
}
