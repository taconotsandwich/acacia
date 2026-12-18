namespace Acacia.Engine.Input;

public readonly struct InputRebind
{
    private readonly InputRebindOperation? _operation;

    internal InputRebind(InputRebindOperation operation) => _operation = operation;

    public bool IsValid => _operation is not null && !_operation.Session.HasEnded && _operation.Slot.User.IsValid;
    public InputRebindStatus Status
    {
        get
        {
            _operation?.Refresh();
            return _operation?.Status ?? InputRebindStatus.Canceled;
        }
    }
    public InputBindingSlot Slot => _operation?.Slot ?? default;
    public InputControlPath Candidate
    {
        get
        {
            _operation?.Refresh();
            return _operation?.Candidate ?? default;
        }
    }
    public InputBindingSlot SwappedWith
    {
        get
        {
            _operation?.Refresh();
            return _operation?.SwappedWith ?? default;
        }
    }

    public void Cancel() => _operation?.Cancel();
}
