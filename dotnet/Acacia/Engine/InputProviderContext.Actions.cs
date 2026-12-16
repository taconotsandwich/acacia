namespace Acacia.Engine;

internal sealed partial class InputProviderContext
{
    private readonly record struct ActionWrite(InputUser User, InputAction Action, InputValue Value);

    private List<ActionWrite> _pendingActions = new(),
        _readyActions = new();
    internal ulong Handle => _handle;

    internal void QueueAction(InputUser user, InputAction action, InputValue value)
    {
        lock (_gate)
        {
            ObjectDisposedException.ThrowIf(_closed, this);
            if (_resolution != InputResolution.Actions)
                throw new InvalidOperationException("Only action-mode providers write actions.");
            if (user.Index < 0 || action.Id == 0 || action.ValueKind != value.Kind)
                throw new ArgumentException("The user, action and value must identify a declared action.");
            _pendingActions.Add(new(user, action, value));
        }
    }

    private unsafe void FlushActions()
    {
        foreach (var write in _readyActions)
        {
            var value = InputEventWriter.NativeValue(write.Value);
            write.Value.TryGetCustom(write.Value.CustomTypeId, write.Value.CustomSchemaHash, out var payload);
            fixed (byte* bytes = payload.Span)
            {
                var status = NativeMethods.acacia_input_provider_write_action(
                    _handle,
                    write.User.Index,
                    write.Action.Id,
                    (IntPtr)(&value),
                    (IntPtr)bytes
                );
                // The user or its pairing may have ended after a background write.
                if (status != StatusCode.InvalidHandle)
                    Check(status);
            }
        }
    }

    internal unsafe bool TakeMaps(out InputUser user, out IReadOnlyList<InputActionMap> maps)
    {
        user = default;
        maps = Array.Empty<InputActionMap>();
        int count = NativeMethods.acacia_input_provider_take_maps(_handle, IntPtr.Zero, IntPtr.Zero, 0);
        if (count < 0)
            return false;
        ulong[] ids = new ulong[count];
        int index;
        fixed (ulong* ptr = ids)
            if (NativeMethods.acacia_input_provider_take_maps(_handle, (IntPtr)(&index), (IntPtr)ptr, count) != count)
                throw new InvalidOperationException("Provider map notification changed while reading.");
        var values = new InputActionMap[count];
        for (int i = 0; i < count; i++)
            values[i] = new(ids[i], MapName(ids[i]));
        user = new(index);
        maps = Array.AsReadOnly(values);
        return true;
    }

    private static unsafe string MapName(ulong id)
    {
        int length = NativeMethods.acacia_input_provider_map_name(id, IntPtr.Zero, 0);
        if (length <= 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
            if (NativeMethods.acacia_input_provider_map_name(id, (IntPtr)ptr, length) != length)
                throw new InvalidOperationException("Input map changed while reading.");
        return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
    }
}
