namespace Acacia.Engine;

public enum AudioEffectParameterShapeKind : byte
{
    Float = 0,
    Integer = 1,
    Boolean = 2,
    Data = 3,
}

public readonly struct AudioEffectParameterShape : IEquatable<AudioEffectParameterShape>
{
    private readonly AudioEffectParameterShapeKind _kind;
    private readonly float _floatMin;
    private readonly float _floatMax;
    private readonly float _floatDefault;
    private readonly int _intMin;
    private readonly int _intMax;
    private readonly int _intDefault;
    private readonly bool _boolDefault;
    private readonly int _maxBytes;
    private readonly ReadOnlyMemory<byte> _dataDefault;

    private AudioEffectParameterShape(
        AudioEffectParameterShapeKind kind,
        float floatMin = 0f,
        float floatMax = 0f,
        float floatDefault = 0f,
        int intMin = 0,
        int intMax = 0,
        int intDefault = 0,
        bool boolDefault = false,
        int maxBytes = 0,
        ReadOnlyMemory<byte> dataDefault = default)
    {
        _kind = kind;
        _floatMin = floatMin;
        _floatMax = floatMax;
        _floatDefault = floatDefault;
        _intMin = intMin;
        _intMax = intMax;
        _intDefault = intDefault;
        _boolDefault = boolDefault;
        _maxBytes = maxBytes;
        _dataDefault = dataDefault;
    }

    public AudioEffectParameterShapeKind Kind => _kind;

    public float FloatMin => _kind == AudioEffectParameterShapeKind.Float
        ? _floatMin
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold float bounds.");

    public float FloatMax => _kind == AudioEffectParameterShapeKind.Float
        ? _floatMax
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold float bounds.");

    public float FloatDefault => _kind == AudioEffectParameterShapeKind.Float
        ? _floatDefault
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold a float default.");

    public int IntegerMin => _kind == AudioEffectParameterShapeKind.Integer
        ? _intMin
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold integer bounds.");

    public int IntegerMax => _kind == AudioEffectParameterShapeKind.Integer
        ? _intMax
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold integer bounds.");

    public int IntegerDefault => _kind == AudioEffectParameterShapeKind.Integer
        ? _intDefault
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold an integer default.");

    public bool BooleanDefault => _kind == AudioEffectParameterShapeKind.Boolean
        ? _boolDefault
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold a boolean default.");

    public int MaxBytes => _kind == AudioEffectParameterShapeKind.Data
        ? _maxBytes
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold a data size bound.");

    public ReadOnlyMemory<byte> DataDefault => _kind == AudioEffectParameterShapeKind.Data
        ? _dataDefault
        : throw new InvalidOperationException($"AudioEffectParameterShape.{_kind} does not hold a data default.");

    public static AudioEffectParameterShape Float(float min, float max, float defaultValue) =>
        new(AudioEffectParameterShapeKind.Float, floatMin: min, floatMax: max, floatDefault: defaultValue);

    public static AudioEffectParameterShape Integer(int min, int max, int defaultValue) =>
        new(AudioEffectParameterShapeKind.Integer, intMin: min, intMax: max, intDefault: defaultValue);

    public static AudioEffectParameterShape Boolean(bool defaultValue) =>
        new(AudioEffectParameterShapeKind.Boolean, boolDefault: defaultValue);

    public static AudioEffectParameterShape Data(int maxBytes, ReadOnlyMemory<byte> defaultValue) =>
        new(AudioEffectParameterShapeKind.Data, maxBytes: maxBytes, dataDefault: defaultValue);

    internal static AudioEffectParameterShape FromNative(
        in FfiAudioEffectParameterInfo info, ReadOnlyMemory<byte> data) => info.Shape switch
    {
        0 => Float(info.FloatMin, info.FloatMax, info.FloatDefault),
        1 => Integer(info.IntMin, info.IntMax, info.IntDefault),
        2 => Boolean(info.BoolDefault != 0),
        3 => Data(checked((int)info.DataMaxBytes), data),
        _ => throw new InvalidOperationException("Unknown audio parameter shape."),
    };

    public bool Equals(AudioEffectParameterShape other) => _kind == other._kind && _kind switch
    {
        AudioEffectParameterShapeKind.Float =>
            EqualityComparer<float>.Default.Equals(_floatMin, other._floatMin)
            && EqualityComparer<float>.Default.Equals(_floatMax, other._floatMax)
            && EqualityComparer<float>.Default.Equals(_floatDefault, other._floatDefault),
        AudioEffectParameterShapeKind.Integer =>
            _intMin == other._intMin && _intMax == other._intMax && _intDefault == other._intDefault,
        AudioEffectParameterShapeKind.Boolean => _boolDefault == other._boolDefault,
        AudioEffectParameterShapeKind.Data =>
            _maxBytes == other._maxBytes && _dataDefault.Span.SequenceEqual(other._dataDefault.Span),
        _ => false,
    };

    public override bool Equals(object? obj) => obj is AudioEffectParameterShape other && Equals(other);

    public override int GetHashCode()
    {
        var hash = new HashCode();
        hash.Add(_kind);
        switch (_kind)
        {
            case AudioEffectParameterShapeKind.Float:
                hash.Add(_floatMin);
                hash.Add(_floatMax);
                hash.Add(_floatDefault);
                break;
            case AudioEffectParameterShapeKind.Integer:
                hash.Add(_intMin);
                hash.Add(_intMax);
                hash.Add(_intDefault);
                break;
            case AudioEffectParameterShapeKind.Boolean:
                hash.Add(_boolDefault);
                break;
            case AudioEffectParameterShapeKind.Data:
                hash.Add(_maxBytes);
                hash.AddBytes(_dataDefault.Span);
                break;
        }
        return hash.ToHashCode();
    }

    public static bool operator ==(AudioEffectParameterShape left, AudioEffectParameterShape right) =>
        left.Equals(right);

    public static bool operator !=(AudioEffectParameterShape left, AudioEffectParameterShape right) =>
        !left.Equals(right);

    public override string ToString() => _kind switch
    {
        AudioEffectParameterShapeKind.Float => $"Float({_floatMin}..{_floatMax}, default {_floatDefault})",
        AudioEffectParameterShapeKind.Integer => $"Integer({_intMin}..{_intMax}, default {_intDefault})",
        AudioEffectParameterShapeKind.Boolean => $"Boolean(default {_boolDefault})",
        AudioEffectParameterShapeKind.Data => $"Data(max {_maxBytes}, default {_dataDefault.Length} bytes)",
        _ => $"AudioEffectParameterShape({(byte)_kind})",
    };
}

public readonly record struct AudioEffectParameterInfo(string Name, AudioEffectParameterShape Shape)
{
    internal static AudioEffectParameterInfo FromNative(
        string name, in FfiAudioEffectParameterInfo info, ReadOnlyMemory<byte> data) =>
        new(name, AudioEffectParameterShape.FromNative(in info, data));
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
        return AudioEffectParameterInfo.FromNative(
            name, in info, info.Shape == 3 ? GetDataParameter(index, true) : default);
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
