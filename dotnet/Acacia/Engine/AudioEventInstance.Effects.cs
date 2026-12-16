namespace Acacia.Engine;

public sealed partial class AudioEventInstance
{
    public int EffectCount
    {
        get
        {
            ThrowIfReleased();
            int count = NativeMethods.acacia_audio_event_get_effect_count(Id);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Event effect count read failed"));
            return count;
        }
    }

    public AudioEffectKind GetEffectKind(int slot)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        int kind = NativeMethods.acacia_audio_event_get_effect_kind(Id, (uint)slot);
        if (kind < 0 || kind > byte.MaxValue || !EnumGuards.IsDefined((AudioEffectKind)kind))
            throw new InvalidOperationException(NativeErrors.Describe("Event effect type read failed"));
        return (AudioEffectKind)kind;
    }

    public int GetEffectParameterCount(int slot)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        int count = NativeMethods.acacia_audio_event_get_effect_param_count(Id, (uint)slot);
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Event effect parameter count read failed"));
        return count;
    }

    public AudioEffectParameterInfo GetEffectParameterInfo(int slot, int index)
    {
        var info = ReadEffectParameterInfo(slot, index);
        string name = AudioInterop.ReadText(Id, (id, buffer, capacity) =>
            NativeMethods.acacia_audio_event_get_effect_param_name(id, (uint)slot, (uint)index, buffer, capacity)
        );
        return AudioEffectParameterInfo.FromNative(
            name,
            in info,
            info.Shape == 3 ? ReadEffectData(slot, index, true) : default
        );
    }

    public unsafe AudioEffectParameterValue GetEffectParameter(int slot, int index)
    {
        var info = ReadEffectParameterInfo(slot, index);
        switch (info.Shape)
        {
            case 0:
                return new AudioEffectParameterValue.Float(
                    RequireFinite(NativeMethods.acacia_audio_event_get_effect_param(Id, (uint)slot, (uint)index))
                );
            case 1:
                int integer;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_event_get_effect_param_int(
                        Id,
                        (uint)slot,
                        (uint)index,
                        (IntPtr)(&integer)
                    ),
                    "Event integer parameter read failed"
                );
                return new AudioEffectParameterValue.Integer(integer);
            case 2:
                byte boolean;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_event_get_effect_param_bool(
                        Id,
                        (uint)slot,
                        (uint)index,
                        (IntPtr)(&boolean)
                    ),
                    "Event boolean parameter read failed"
                );
                return new AudioEffectParameterValue.Boolean(boolean != 0);
            case 3:
                return new AudioEffectParameterValue.Data(ReadEffectData(slot, index, false));
            default:
                throw new InvalidOperationException("Unknown event effect parameter type.");
        }
    }

    public unsafe void SetEffectParameter(int slot, int index, AudioEffectParameterValue value)
    {
        ValidateEffectSlot(slot);
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        ArgumentOutOfRangeException.ThrowIfGreaterThanOrEqual(index, 64);
        ArgumentNullException.ThrowIfNull(value);
        if (value is AudioEffectParameterValue.Float number)
            RuntimeReferenceGuards.RequireFinite(number.Value, nameof(value));
        if (value is AudioEffectParameterValue.Data payload)
            ArgumentOutOfRangeException.ThrowIfGreaterThan(payload.Value.Length, 65_536);
        ThrowIfReleased();
        StatusCode status;
        switch (value)
        {
            case AudioEffectParameterValue.Float floating:
                status = NativeMethods.acacia_audio_event_set_effect_param(Id, (uint)slot, (uint)index, floating.Value);
                break;
            case AudioEffectParameterValue.Integer integer:
                status = NativeMethods.acacia_audio_event_set_effect_param_int(
                    Id,
                    (uint)slot,
                    (uint)index,
                    integer.Value
                );
                break;
            case AudioEffectParameterValue.Boolean boolean:
                status = NativeMethods.acacia_audio_event_set_effect_param_bool(
                    Id,
                    (uint)slot,
                    (uint)index,
                    boolean.Value ? (byte)1 : (byte)0
                );
                break;
            case AudioEffectParameterValue.Data data:
                fixed (byte* bytes = data.Value.Span)
                    status = NativeMethods.acacia_audio_event_set_effect_param_data(
                        Id,
                        (uint)slot,
                        (uint)index,
                        (IntPtr)bytes,
                        data.Value.Length
                    );
                break;
            default:
                throw new ArgumentException("Unknown audio effect parameter value type.", nameof(value));
        }
        AudioInterop.Check(status, "Event effect parameter change failed");
    }

    private unsafe FfiAudioEffectParameterInfo ReadEffectParameterInfo(int slot, int index)
    {
        ValidateEffectSlot(slot);
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        ArgumentOutOfRangeException.ThrowIfGreaterThanOrEqual(index, 64);
        ThrowIfReleased();
        FfiAudioEffectParameterInfo info;
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_get_effect_param_info(Id, (uint)slot, (uint)index, (IntPtr)(&info)),
            "Event effect parameter description read failed"
        );
        return info;
    }

    private unsafe byte[] ReadEffectData(int slot, int index, bool defaultValue)
    {
        byte readDefault = defaultValue ? (byte)1 : (byte)0;
        int length = NativeMethods.acacia_audio_event_get_effect_param_data(
            Id,
            (uint)slot,
            (uint)index,
            readDefault,
            IntPtr.Zero,
            0
        );
        if (length < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Event data parameter read failed"));
        byte[] data = new byte[length];
        fixed (byte* bytes = data)
        {
            if (
                NativeMethods.acacia_audio_event_get_effect_param_data(
                    Id,
                    (uint)slot,
                    (uint)index,
                    readDefault,
                    (IntPtr)bytes,
                    length
                ) != length
            )
                throw new InvalidOperationException("Event data parameter changed during the read.");
        }
        return data;
    }

    public bool GetEffectBypass(int slot)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        return AudioInterop.ReadBool(
            NativeMethods.acacia_audio_event_get_effect_bypass(Id, (uint)slot),
            "Event effect bypass read failed"
        );
    }

    public void SetEffectBypass(int slot, bool bypass)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_set_effect_bypass(Id, (uint)slot, bypass ? (byte)1 : (byte)0),
            "Event effect bypass change failed"
        );
    }

    private static void ValidateEffectSlot(int slot)
    {
        if (slot is < 0 or >= 8)
            throw new ArgumentOutOfRangeException(nameof(slot));
    }
}
