namespace Acacia.Engine;

internal sealed partial class InputSession
{
    private readonly List<InputRebindOperation> _rebinds = new();

    internal unsafe InputRebind StartRebind(InputBindingSlot slot, in InputRebindOptions options)
    {
        if (options.Timeout < TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(nameof(options));
        EnumGuards.ThrowIfUndefined(options.Conflicts, nameof(options));
        InputBindingKey key = slot.Key;
        ulong handle = NativeMethods.acacia_input_rebind_start(
            (IntPtr)(&key),
            options.CancelWith.Id,
            options.Timeout.TotalSeconds,
            (byte)options.Conflicts
        );
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Input rebind start failed"));
        var operation = new InputRebindOperation(this, slot, handle);
        _rebinds.Add(operation);
        return new(operation);
    }

    private void CancelRebinds()
    {
        foreach (var operation in _rebinds)
            operation.Cancel();
        _rebinds.Clear();
    }

    internal List<InputRebindOperation>? TakeFinishedRebinds()
    {
        List<InputRebindOperation>? finished = null;
        for (int i = 0; i < _rebinds.Count; )
        {
            var operation = _rebinds[i];
            operation.Refresh();
            if (operation.Status == InputRebindStatus.Listening)
            {
                i++;
                continue;
            }
            (finished ??= new()).Add(operation);
            _rebinds.RemoveAt(i);
        }
        return finished;
    }
}
