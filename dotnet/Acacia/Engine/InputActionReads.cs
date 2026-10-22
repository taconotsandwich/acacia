namespace Acacia.Engine;

/// <summary>Native reads of one user's state for one action id.</summary>
internal static class InputActionReads
{
    internal static bool IsActuated(int user, ulong actionId) =>
        ReadNativeBool(NativeMethods.acacia_input_is_pressed(user, actionId), nameof(IsActuated));

    internal static bool StartedThisFrame(int user, ulong actionId) =>
        ReadNativeBool(NativeMethods.acacia_input_was_pressed(user, actionId), nameof(StartedThisFrame));

    internal static bool PerformedThisFrame(int user, ulong actionId) =>
        ReadNativeBool(NativeMethods.acacia_input_was_performed(user, actionId), nameof(PerformedThisFrame));

    internal static bool CanceledThisFrame(int user, ulong actionId) =>
        ReadNativeBool(NativeMethods.acacia_input_was_released(user, actionId), nameof(CanceledThisFrame));

    internal static ActionPhase Phase(int user, ulong actionId)
    {
        var phase = NativeMethods.acacia_input_get_phase(user, actionId);
        InputGuards.RequireActionPhase(phase, nameof(Phase));
        return phase;
    }

    internal static TimeSpan PhaseDuration(int user, ulong actionId) =>
        TimeSpan.FromSeconds(RequireDuration(
            NativeMethods.acacia_input_phase_duration(user, actionId),
            nameof(PhaseDuration)));

    internal static bool WasPerformedWithin(int user, ulong actionId, TimeSpan window) =>
        ReadNativeBool(
            NativeMethods.acacia_input_was_performed_within(user, actionId, InputGuards.RequireWindow(window, nameof(window))),
            nameof(WasPerformedWithin));

    internal static bool WasCanceledWithin(int user, ulong actionId, TimeSpan window) =>
        ReadNativeBool(
            NativeMethods.acacia_input_was_released_within(user, actionId, InputGuards.RequireWindow(window, nameof(window))),
            nameof(WasCanceledWithin));

    internal static int PressCount(int user, ulong actionId, TimeSpan window) =>
        checked((int)NativeMethods.acacia_input_press_count(user, actionId, InputGuards.RequireWindow(window, nameof(window))));

    internal static int ReadHistory(int user, ulong actionId, Span<InputIntent> destination, TimeSpan window)
    {
        double windowSeconds = InputGuards.RequireWindow(window, nameof(window));
        int payloadRequired = 0;
        int count;
        unsafe
        {
            count = NativeMethods.acacia_input_read_history_with_payloads(
                user, actionId,
                windowSeconds,
                IntPtr.Zero,
                0,
                IntPtr.Zero,
                0,
                (IntPtr)(&payloadRequired));
        }
        if (count < 0)
            throw new InvalidOperationException("Input action history read failed.");
        if (payloadRequired < 0)
            throw new InvalidOperationException("Input action history payload size read failed.");
        if (count == 0 || destination.Length == 0)
            return count;

        int capacity = Math.Min(count, destination.Length);
        IntentEntry[] entries = new IntentEntry[capacity];
        byte[] payload = payloadRequired > 0 ? new byte[payloadRequired] : Array.Empty<byte>();
        unsafe
        {
            fixed (IntentEntry* ptr = entries)
            {
                int readCount;
                if (payload.Length > 0)
                {
                    fixed (byte* payloadPtr = payload)
                    {
                        readCount = NativeMethods.acacia_input_read_history_with_payloads(
                            user, actionId,
                            windowSeconds,
                            (IntPtr)ptr,
                            capacity,
                            (IntPtr)payloadPtr,
                            payload.Length,
                            (IntPtr)(&payloadRequired));
                    }
                }
                else
                {
                    readCount = NativeMethods.acacia_input_read_history_with_payloads(
                        user, actionId,
                        windowSeconds,
                        (IntPtr)ptr,
                        capacity,
                        IntPtr.Zero,
                        0,
                        (IntPtr)(&payloadRequired));
                }

                if (readCount < 0)
                    throw new InvalidOperationException("Input action history read failed.");
                if (payloadRequired < 0 || payloadRequired > payload.Length)
                    throw new InvalidOperationException("Input action history payload read failed.");
            }
        }

        for (int i = 0; i < capacity; i++)
            destination[i] = new InputIntent(entries[i], payload);
        return count;
    }

    internal static InputValue ReadValue(
        int user,
        ulong actionId,
        string path,
        InputValueKind valueKind,
        ulong customTypeId = 0UL,
        ulong customSchemaHash = 0UL)
    {
        switch (valueKind)
        {
            case InputValueKind.None:
                return ReadTaggedValue(user, actionId);
            case InputValueKind.Button:
                return InputValue.FromButton(
                    ReadNativeBool(NativeMethods.acacia_input_get_value_bool(user, actionId), nameof(valueKind)));
            case InputValueKind.Axis:
                unsafe
                {
                    float value;
                    StatusCode status = NativeMethods.acacia_input_get_value(user, actionId, (IntPtr)(&value));
                    if (status != StatusCode.Ok)
                        throw new InvalidOperationException(NativeErrors.Describe($"Input action '{path}' axis read failed", status));
                    return InputValue.FromAxis(value);
                }
            case InputValueKind.Vector2:
                unsafe
                {
                    Vec2 raw;
                    StatusCode status = NativeMethods.acacia_input_get_value_vec2(user, actionId, (IntPtr)(&raw));
                    if (status != StatusCode.Ok)
                        throw new InvalidOperationException(NativeErrors.Describe($"Input action '{path}' vector2 read failed", status));
                    return InputValue.FromVector2(new System.Numerics.Vector2(raw.X, raw.Y));
                }
            case InputValueKind.Vector3:
                return RequireTaggedKind(ReadTaggedValue(user, actionId), InputValueKind.Vector3);
            case InputValueKind.Quaternion:
                return RequireTaggedKind(ReadTaggedValue(user, actionId), InputValueKind.Quaternion);
            case InputValueKind.Pose:
                return RequireTaggedKind(ReadTaggedValue(user, actionId), InputValueKind.Pose);
            case InputValueKind.Custom:
                return ReadCustomValue(user, actionId, customTypeId, customSchemaHash);
            default:
                throw new ArgumentOutOfRangeException(nameof(valueKind), valueKind, "Unknown input value kind.");
        }
    }

    private static unsafe InputValue ReadTaggedValue(int user, ulong actionId)
    {
        ControlValue value;
        StatusCode status = NativeMethods.acacia_input_get_value_tagged(user, actionId, (IntPtr)(&value));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input action tagged value read failed", status));

        if (value.ValueType == 255)
        {
            ulong typeId = value.CustomTypeId != 0UL
                ? value.CustomTypeId
                : NativeMethods.acacia_input_action_value_type_id(user, actionId);
            ulong schemaHash = value.CustomSchemaHash != 0UL
                ? value.CustomSchemaHash
                : NativeMethods.acacia_input_action_value_schema_hash(user, actionId);
            if (typeId == 0UL || schemaHash == 0UL)
                throw new InvalidOperationException("Input custom action schema is missing.");
            InputGuards.RequireBoolByte(value.CustomActuated, nameof(value));
            return ReadCustomValue(user, actionId, typeId, schemaHash, value.CustomActuated != 0);
        }

        return InputValue.FromNative(
            value.ValueType,
            value.ValueF0,
            value.ValueF1,
            value.ValueF2,
            value.ValueF3,
            value.ValueF4,
            value.ValueF5,
            value.ValueF6);
    }

    private static unsafe InputValue ReadCustomValue(
        int user,
        ulong actionId,
        ulong customTypeId,
        ulong customSchemaHash,
        bool? customActuated = null)
    {
        ulong typeId = customTypeId != 0UL
            ? customTypeId
            : NativeMethods.acacia_input_action_value_type_id(user, actionId);
        ulong schemaHash = customSchemaHash != 0UL
            ? customSchemaHash
            : NativeMethods.acacia_input_action_value_schema_hash(user, actionId);
        if (typeId == 0UL || schemaHash == 0UL)
            throw new InvalidOperationException("Input custom action schema is missing.");

        bool isActuated = customActuated ?? false;
        if (!customActuated.HasValue)
        {
            ControlValue tagged;
            StatusCode taggedStatus = NativeMethods.acacia_input_get_value_tagged(user, actionId, (IntPtr)(&tagged));
            if (taggedStatus != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input action tagged value read failed", taggedStatus));
            if (tagged.ValueType == 255)
            {
                InputGuards.RequireBoolByte(tagged.CustomActuated, nameof(tagged));
                isActuated = tagged.CustomActuated != 0;
            }
        }

        int required = 0;
        StatusCode status = NativeMethods.acacia_input_get_value_custom(
            user, actionId,
            typeId,
            schemaHash,
            IntPtr.Zero,
            0,
            (IntPtr)(&required));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input action custom value size read failed", status));
        if (required < 0)
            throw new InvalidOperationException("Input action custom value size read failed.");
        if (required == 0)
            return InputValue.FromCustom(typeId, schemaHash, isActuated, ReadOnlySpan<byte>.Empty);

        byte[] payload = new byte[required];
        fixed (byte* payloadPtr = payload)
        {
            status = NativeMethods.acacia_input_get_value_custom(
                user, actionId,
                typeId,
                schemaHash,
                (IntPtr)payloadPtr,
                payload.Length,
                (IntPtr)(&required));
        }
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input action custom value read failed", status));
        if (required < 0 || required > payload.Length)
            throw new InvalidOperationException("Input action custom value read failed.");
        return InputValue.FromCustom(typeId, schemaHash, isActuated, payload);
    }

    private static double RequireDuration(double seconds, string name)
    {
        InputGuards.RequireFinite(seconds, name);
        if (seconds < 0.0)
            throw new InvalidOperationException($"{name} must be non-negative.");
        return seconds;
    }

    private static InputValue RequireTaggedKind(InputValue value, InputValueKind expectedKind)
    {
        if (value.Kind == expectedKind)
            return value;
        if (value.Kind == InputValueKind.None)
            throw new InvalidOperationException($"Input action value is unavailable; expected {expectedKind}.");
        throw new InvalidOperationException($"Input action value is {value.Kind}; expected {expectedKind}.");
    }

    private static bool ReadNativeBool(byte value, string name)
    {
        InputGuards.RequireBoolByte(value, name);
        return value != 0;
    }
}
