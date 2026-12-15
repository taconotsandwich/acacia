namespace Acacia.Engine;

public abstract record AudioEffectParameterInfo(string Name)
{
    public sealed record Float(string Name, float Min, float Max, float Default) : AudioEffectParameterInfo(Name);
    public sealed record Integer(string Name, int Min, int Max, int Default) : AudioEffectParameterInfo(Name);
    public sealed record Boolean(string Name, bool Default) : AudioEffectParameterInfo(Name);
    public sealed record Data(string Name, int MaxBytes, ReadOnlyMemory<byte> Default) : AudioEffectParameterInfo(Name);

    internal static AudioEffectParameterInfo FromNative(string name, in FfiAudioEffectParameterInfo info, ReadOnlyMemory<byte> data) => info.Kind switch
    {
        0 => new Float(name, info.FloatMin, info.FloatMax, info.FloatDefault),
        1 => new Integer(name, info.IntMin, info.IntMax, info.IntDefault),
        2 => new Boolean(name, info.BoolDefault != 0),
        3 => new Data(name, checked((int)info.DataMaxBytes), data),
        _ => throw new InvalidOperationException("Unknown audio parameter type."),
    };
}

public readonly partial record struct AudioEffect
{
    public int ParameterCount
    {
        get
        {
            int count = NativeMethods.acacia_audio_effect_get_param_count(RequireHandle());
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio parameter count read failed"));
            return count;
        }
    }

    public unsafe AudioEffectParameterInfo GetParameterInfo(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        var handle = RequireHandle();
        FfiAudioEffectParameterInfo info;
        AudioInterop.Check(NativeMethods.acacia_audio_effect_get_param_info(handle, (uint)index, (IntPtr)(&info)),
            "Audio parameter description read failed");
        string name = AudioInterop.ReadText(handle.TargetId, (_, buffer, capacity) =>
            NativeMethods.acacia_audio_effect_get_param_name(handle, (uint)index, buffer, capacity));
        return AudioEffectParameterInfo.FromNative(name, in info, info.Kind == 3 ? GetDataParameter(index, true) : default);
    }

    public void SetIntegerParameter(int index, int value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        AudioInterop.Check(NativeMethods.acacia_audio_effect_set_param_int(RequireHandle(), (uint)index, value),
            "Audio integer parameter change failed");
    }

    public unsafe int GetIntegerParameter(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        int value;
        AudioInterop.Check(NativeMethods.acacia_audio_effect_get_param_int(RequireHandle(), (uint)index, (IntPtr)(&value)),
            "Audio integer parameter read failed");
        return value;
    }

    public void SetBooleanParameter(int index, bool value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        AudioInterop.Check(NativeMethods.acacia_audio_effect_set_param_bool(RequireHandle(), (uint)index, value ? (byte)1 : (byte)0),
            "Audio boolean parameter change failed");
    }

    public unsafe bool GetBooleanParameter(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        byte value;
        AudioInterop.Check(NativeMethods.acacia_audio_effect_get_param_bool(RequireHandle(), (uint)index, (IntPtr)(&value)),
            "Audio boolean parameter read failed");
        return value != 0;
    }

    public unsafe void SetDataParameter(int index, ReadOnlySpan<byte> value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        if (value.Length > 65_536)
            throw new ArgumentOutOfRangeException(nameof(value), "Audio parameter data exceeds 65536 bytes.");
        fixed (byte* data = value)
            AudioInterop.Check(NativeMethods.acacia_audio_effect_set_param_data(RequireHandle(), (uint)index, (IntPtr)data, value.Length),
                "Audio data parameter change failed");
    }

    /// <returns>The required byte count. An undersized destination is left untouched.</returns>
    public unsafe int ReadDataParameter(int index, Span<byte> destination, bool defaultValue = false)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        fixed (byte* data = destination)
        {
            int length = NativeMethods.acacia_audio_effect_get_param_data(RequireHandle(), (uint)index,
                defaultValue ? (byte)1 : (byte)0, (IntPtr)data, destination.Length);
            if (length < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio data parameter read failed"));
            return length;
        }
    }

    public byte[] GetDataParameter(int index, bool defaultValue = false)
    {
        int length = ReadDataParameter(index, Span<byte>.Empty, defaultValue);
        byte[] data = new byte[length];
        if (ReadDataParameter(index, data, defaultValue) != length)
            throw new InvalidOperationException("Audio parameter data changed during the read.");
        return data;
    }
}
