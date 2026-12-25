#nullable enable
using System.Numerics;
using System.Text.Json;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Curves;

/// <summary>
/// Canonical keyed curve evaluated through the engine's native curve evaluator.
/// </summary>
public sealed class Curve<T>
{
    private const uint FlagHasInTangent = 1u << 0;
    private const uint FlagHasOutTangent = 1u << 1;
    private const uint FlagHasEase = 1u << 2;
    private const uint FlagHasInWeight = 1u << 3;
    private const uint FlagHasOutWeight = 1u << 4;

    private readonly CurveKey<T>[] _keys;
    private readonly float[] _times;
    private readonly FfiCurveKey[]? _nativeKeys;
    private readonly CurveExtrapolation _preExtrapolation;
    private readonly CurveExtrapolation _postExtrapolation;

    [NoRustTwin("Exposes the whole key list. Rust key reads a single index.")]
    public IReadOnlyList<CurveKey<T>> Keys { get; }
    public CurveInterpolation Interpolation { get; }
    public float Duration => _keys.Length == 0 ? 0f : _keys[^1].Time;

    /// <summary>How many keys the curve holds.</summary>
    public int Count => _keys.Length;

    /// <summary>Whether the curve holds no keys.</summary>
    public bool IsEmpty => _keys.Length == 0;

    /// <summary>How the curve continues before its first key.</summary>
    public CurveExtrapolation PreExtrapolation
    {
        get => _preExtrapolation;
        init
        {
            EnumGuards.ThrowIfUndefined(value, nameof(PreExtrapolation));
            _preExtrapolation = value;
        }
    }

    /// <summary>How the curve continues after its last key.</summary>
    public CurveExtrapolation PostExtrapolation
    {
        get => _postExtrapolation;
        init
        {
            EnumGuards.ThrowIfUndefined(value, nameof(PostExtrapolation));
            _postExtrapolation = value;
        }
    }

    public Curve(IEnumerable<CurveKey<T>> keys, CurveInterpolation interpolation = CurveInterpolation.Linear)
        : this(keys, interpolation, normalized: false) { }

    private unsafe Curve(IEnumerable<CurveKey<T>> keys, CurveInterpolation interpolation, bool normalized)
    {
        ArgumentNullException.ThrowIfNull(keys);
        EnumGuards.ThrowIfUndefined(interpolation, nameof(interpolation));
        _keys = keys.ToArray();

        foreach (var key in _keys)
        {
            if (!float.IsFinite(key.Time))
                throw new ArgumentOutOfRangeException(nameof(keys), key.Time, "Curve key times must be finite.");
            ValidateValue(key.Value);
            if (key.HasInTangent)
                ValidateValue(key.InTangent);
            if (key.HasOutTangent)
                ValidateValue(key.OutTangent);
            if (key.Ease is { } ease && !ease.IsValid)
                throw new ArgumentOutOfRangeException(nameof(keys), "Curve key contains an invalid Ease.");
            if (!IsWeight(key.InWeight) || !IsWeight(key.OutWeight))
                throw new ArgumentOutOfRangeException(nameof(keys), "Curve key weights must lie in [0, 1].");
        }

        if (!normalized)
            Array.Sort(_keys, static (a, b) => a.Time.CompareTo(b.Time));

        for (int i = 1; i < _keys.Length; i++)
        {
            if (_keys[i].Time <= _keys[i - 1].Time)
                throw new ArgumentException("Curve key times must be finite and strictly increasing.", nameof(keys));
        }

        _times = new float[_keys.Length];
        for (int i = 0; i < _keys.Length; i++)
            _times[i] = _keys[i].Time;

        if (TryGetNumericShape(out ValueShape shape))
        {
            _nativeKeys = new FfiCurveKey[_keys.Length];
            for (int i = 0; i < _keys.Length; i++)
                _nativeKeys[i] = ToNativeKey(_keys[i]);

            fixed (FfiCurveKey* ptr = _nativeKeys)
            {
                StatusCode status = NativeMethods.acacia_curve_validate_keys(
                    (IntPtr)ptr,
                    checked((uint)_nativeKeys.Length),
                    (byte)interpolation,
                    (byte)shape,
                    normalized ? (byte)1 : (byte)0
                );
                if (status != StatusCode.Ok)
                    throw new ArgumentOutOfRangeException(
                        nameof(keys),
                        "Invalid curve keys or Hermite segment overflow."
                    );
            }
        }
        else if (normalized)
        {
            throw new NotSupportedException($"Normalized curve is not supported for discrete type {typeof(T).Name}.");
        }

        Keys = Array.AsReadOnly(_keys);
        Interpolation = interpolation;
    }

    /// <summary>A linear curve through <paramref name="keys"/>, sorted by time.</summary>
    public static Curve<T> FromKeys(IEnumerable<CurveKey<T>> keys) => new(keys, CurveInterpolation.Linear);

    /// <summary>A linear curve through <paramref name="pairs"/> of time and value, sorted by time.</summary>
    public static Curve<T> FromPairs(IEnumerable<(float Time, T Value)> pairs)
    {
        ArgumentNullException.ThrowIfNull(pairs);
        return FromKeys(pairs.Select(pair => new CurveKey<T>(pair.Time, pair.Value)));
    }

    /// <summary>A single-key curve holding <paramref name="value"/>.</summary>
    public static Curve<T> Constant(T value) => FromKeys([new CurveKey<T>(0f, value)]);

    /// <summary>Construct a strictly normalized <c>[0, 1]</c> curve for tween easing.</summary>
    public static Curve<T> CreateNormalized(ReadOnlySpan<CurveKey<T>> keys, CurveInterpolation interpolation) =>
        new(keys.ToArray(), interpolation, normalized: true);

    /// <summary>Sample a scalar function once at creation into a normalized linear <c>[0, 1]</c> curve.</summary>
    public static Curve<float> Bake(Func<float, float> function, int sampleCount)
    {
        ArgumentNullException.ThrowIfNull(function);
        if (sampleCount < 2 || sampleCount > 65_536)
            throw new ArgumentOutOfRangeException(
                nameof(sampleCount),
                sampleCount,
                "Sample count must lie in 2..=65536."
            );
        var keys = new CurveKey<float>[sampleCount];
        for (int i = 0; i < keys.Length; i++)
        {
            float t = (float)i / (sampleCount - 1);
            keys[i] = new CurveKey<float>(t, function(t));
        }
        return Curve<float>.CreateNormalized(keys, CurveInterpolation.Linear);
    }

    public unsafe (int Lower, float Alpha) FindSegment(float time)
    {
        if (!float.IsFinite(time))
            throw new ArgumentOutOfRangeException(nameof(time), time, "Sample time must be finite.");
        uint lower = 0;
        float alpha = 0f;
        fixed (float* ptr = _times)
        {
            CheckStatus(
                NativeMethods.acacia_curve_find_segment(
                    (IntPtr)ptr,
                    checked((uint)_times.Length),
                    time,
                    (IntPtr)(&lower),
                    (IntPtr)(&alpha)
                )
            );
        }
        return (checked((int)lower), alpha);
    }

    [NoRustTwin("Step sampling is distinct from interpolating the curve.")]
    public unsafe T? SampleStep(float time)
    {
        if (!float.IsFinite(time))
            throw new ArgumentOutOfRangeException(nameof(time), time, "Sample time must be finite.");
        if (_keys.Length == 0)
            return default;
        CheckStatus(
            NativeMethods.acacia_curve_wrap_time(
                _times[0],
                _times[^1],
                (byte)PreExtrapolation,
                (byte)PostExtrapolation,
                time,
                (IntPtr)(&time)
            )
        );
        return _keys[StepIndex(time)].Value;
    }

    /// <summary>Index of the key a stepped curve holds at <paramref name="time"/>: the last key at or
    /// before it, or <c>0</c> before the first key.</summary>
    public unsafe int StepIndex(float time)
    {
        if (!float.IsFinite(time))
            throw new ArgumentOutOfRangeException(nameof(time), time, "Sample time must be finite.");
        uint index = 0;
        fixed (float* ptr = _times)
        {
            CheckStatus(
                NativeMethods.acacia_curve_step_index((IntPtr)ptr, checked((uint)_times.Length), time, (IntPtr)(&index))
            );
        }
        return checked((int)index);
    }

    /// <summary>Read the key at <paramref name="index"/>, or return false past the keys.</summary>
    public bool TryKey(int index, out CurveKey<T> key)
    {
        bool inside = (uint)index < (uint)_keys.Length;
        key = inside ? _keys[index] : default;
        return inside;
    }

    /// <summary>Whether <see cref="CurveExtensions"/> can evaluate the curve at <paramref name="time"/>.</summary>
    internal bool CanEvaluate(float time) => float.IsFinite(time) && _keys.Length != 0;

    internal unsafe FfiCurveValue SampleNative(ValueShape shape, float time) =>
        ReadNative(shape, time, &NativeMethods.acacia_curve_sample);

    /// <summary>How fast the curve changes at <paramref name="time"/>, as the native rate lanes.</summary>
    internal unsafe FfiCurveValue SampleDerivativeNative(ValueShape shape, float time) =>
        ReadNative(shape, time, &NativeMethods.acacia_curve_sample_derivative);

    private unsafe FfiCurveValue ReadNative(
        ValueShape shape,
        float time,
        delegate* <IntPtr, uint, byte, byte, byte, byte, float, IntPtr, StatusCode> read
    )
    {
        if (!float.IsFinite(time))
            throw new ArgumentOutOfRangeException(nameof(time), time, "Sample time must be finite.");
        if (_nativeKeys is null)
            throw new NotSupportedException($"Native interpolation is not supported for {typeof(T).Name}.");
        FfiCurveValue result = default;
        fixed (FfiCurveKey* ptr = _nativeKeys)
        {
            CheckStatus(
                read(
                    (IntPtr)ptr,
                    checked((uint)_nativeKeys.Length),
                    (byte)Interpolation,
                    (byte)PreExtrapolation,
                    (byte)PostExtrapolation,
                    (byte)shape,
                    time,
                    (IntPtr)(&result)
                )
            );
        }
        return result;
    }

    private static bool TryGetNumericShape(out ValueShape shape)
    {
        if (typeof(T) == typeof(float))
        {
            shape = ValueShape.Float;
            return true;
        }
        if (typeof(T) == typeof(Vector2))
        {
            shape = ValueShape.Vec2;
            return true;
        }
        if (typeof(T) == typeof(Vector3))
        {
            shape = ValueShape.Vec3;
            return true;
        }
        if (typeof(T) == typeof(Vector4))
        {
            shape = ValueShape.Vec4;
            return true;
        }
        if (typeof(T) == typeof(Quaternion))
        {
            shape = ValueShape.Quat;
            return true;
        }
        if (typeof(T) == typeof(Color))
        {
            shape = ValueShape.Color;
            return true;
        }
        shape = default;
        return false;
    }

    private static FfiCurveKey ToNativeKey(CurveKey<T> key)
    {
        uint flags = 0;
        FfiCurveValue inTan = default;
        FfiCurveValue outTan = default;
        FfiEase ease = default;
        if (key.HasInTangent)
        {
            flags |= FlagHasInTangent;
            inTan = PackValue(key.InTangent!);
        }
        if (key.HasOutTangent)
        {
            flags |= FlagHasOutTangent;
            outTan = PackValue(key.OutTangent!);
        }
        if (key.Ease is { } segmentEase)
        {
            flags |= FlagHasEase;
            ease = segmentEase.Wire;
        }
        if (key.InWeight.HasValue)
            flags |= FlagHasInWeight;
        if (key.OutWeight.HasValue)
            flags |= FlagHasOutWeight;
        return new FfiCurveKey
        {
            Time = key.Time,
            Value = PackValue(key.Value),
            InTangent = inTan,
            OutTangent = outTan,
            InWeight = key.InWeight ?? 0f,
            OutWeight = key.OutWeight ?? 0f,
            Ease = ease,
            Flags = flags,
        };
    }

    private static bool IsWeight(float? weight) => weight is not { } w || w is >= 0f and <= 1f;

    private static FfiCurveValue PackValue(T value) =>
        value switch
        {
            float s => new FfiCurveValue { X = s },
            Vector2 v => new FfiCurveValue { X = v.X, Y = v.Y },
            Vector3 v => new FfiCurveValue
            {
                X = v.X,
                Y = v.Y,
                Z = v.Z,
            },
            Vector4 v => new FfiCurveValue
            {
                X = v.X,
                Y = v.Y,
                Z = v.Z,
                W = v.W,
            },
            Quaternion q => new FfiCurveValue
            {
                X = q.X,
                Y = q.Y,
                Z = q.Z,
                W = q.W,
            },
            Color c => new FfiCurveValue
            {
                X = c.R,
                Y = c.G,
                Z = c.B,
                W = c.A,
            },
            _ => default,
        };

    private static void ValidateValue(T? value)
    {
        switch (value)
        {
            case float s:
                if (!float.IsFinite(s))
                    throw new ArgumentOutOfRangeException(nameof(value), "Curve key scalar must be finite.");
                break;
            case Vector2 v:
                if (!float.IsFinite(v.X) || !float.IsFinite(v.Y))
                    throw new ArgumentOutOfRangeException(nameof(value), "Curve key Vector2 must be finite.");
                break;
            case Vector3 v:
                if (!float.IsFinite(v.X) || !float.IsFinite(v.Y) || !float.IsFinite(v.Z))
                    throw new ArgumentOutOfRangeException(nameof(value), "Curve key Vector3 must be finite.");
                break;
            case Vector4 v:
                if (!float.IsFinite(v.X) || !float.IsFinite(v.Y) || !float.IsFinite(v.Z) || !float.IsFinite(v.W))
                    throw new ArgumentOutOfRangeException(nameof(value), "Curve key Vector4 must be finite.");
                break;
            case Quaternion q:
                if (!float.IsFinite(q.X) || !float.IsFinite(q.Y) || !float.IsFinite(q.Z) || !float.IsFinite(q.W))
                    throw new ArgumentOutOfRangeException(nameof(value), "Curve key Quaternion must be finite.");
                break;
        }
    }

    private static void CheckStatus(StatusCode status)
    {
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentOutOfRangeException(null, "Invalid curve evaluation arguments.");
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native curve operation failed with status {status}.");
    }

    internal unsafe bool IsNormalized
    {
        get
        {
            if (_nativeKeys is null || !TryGetNumericShape(out ValueShape shape))
                return false;
            fixed (FfiCurveKey* ptr = _nativeKeys)
            {
                return NativeMethods.acacia_curve_validate_keys(
                        (IntPtr)ptr,
                        checked((uint)_nativeKeys.Length),
                        (byte)Interpolation,
                        (byte)shape,
                        1
                    ) == StatusCode.Ok;
            }
        }
    }

    internal static void WriteScalarJson(Curve<float> curve, Utf8JsonWriter writer)
    {
        writer.WriteStartObject();
        writer.WriteString("interpolation", Enum.GetName(curve.Interpolation) ?? nameof(CurveInterpolation.Linear));
        if (curve.PreExtrapolation != CurveExtrapolation.Clamp)
            writer.WriteString("pre_extrapolation", Enum.GetName(curve.PreExtrapolation));
        if (curve.PostExtrapolation != CurveExtrapolation.Clamp)
            writer.WriteString("post_extrapolation", Enum.GetName(curve.PostExtrapolation));
        writer.WriteStartArray("keys");
        foreach (CurveKey<float> key in curve._keys)
        {
            writer.WriteStartObject();
            writer.WriteNumber("time", key.Time);
            writer.WriteNumber("value", key.Value);
            if (key.HasInTangent)
                writer.WriteNumber("in_tangent", key.InTangent);
            if (key.HasOutTangent)
                writer.WriteNumber("out_tangent", key.OutTangent);
            if (key.InWeight is { } inWeight)
                writer.WriteNumber("in_weight", inWeight);
            if (key.OutWeight is { } outWeight)
                writer.WriteNumber("out_weight", outWeight);
            if (key.Ease is { } ease)
            {
                writer.WritePropertyName("ease");
                ease.WriteJson(writer);
            }
            writer.WriteEndObject();
        }
        writer.WriteEndArray();
        writer.WriteEndObject();
    }

    internal static Curve<float> ReadScalarJson(JsonElement element)
    {
        CurveInterpolation interpolation = element.TryGetProperty("interpolation", out JsonElement interpEl)
            ? Enum.Parse<CurveInterpolation>(interpEl.GetString()!)
            : CurveInterpolation.Linear;
        CurveExtrapolation preExtrapolation = ReadExtrapolation(element, "pre_extrapolation");
        CurveExtrapolation postExtrapolation = ReadExtrapolation(element, "post_extrapolation");
        JsonElement keysEl = element.GetProperty("keys");
        var keys = new CurveKey<float>[keysEl.GetArrayLength()];
        int i = 0;
        foreach (JsonElement item in keysEl.EnumerateArray())
        {
            float time = item.GetProperty("time").GetSingle();
            float value = item.GetProperty("value").GetSingle();
            bool hasIn =
                item.TryGetProperty("in_tangent", out JsonElement inEl) && inEl.ValueKind != JsonValueKind.Null;
            bool hasOut =
                item.TryGetProperty("out_tangent", out JsonElement outEl) && outEl.ValueKind != JsonValueKind.Null;
            Ease? keyEase =
                item.TryGetProperty("ease", out JsonElement easeEl) && easeEl.ValueKind != JsonValueKind.Null
                    ? Ease.ReadJson(easeEl)
                    : null;
            keys[i++] = ScalarKey(
                time,
                value,
                hasIn ? inEl.GetSingle() : null,
                hasOut ? outEl.GetSingle() : null,
                keyEase,
                ReadWeight(item, "in_weight"),
                ReadWeight(item, "out_weight")
            );
        }
        return new Curve<float>(keys, interpolation, normalized: true)
        {
            PreExtrapolation = preExtrapolation,
            PostExtrapolation = postExtrapolation,
        };
    }

    /// <summary>The keys as the C ABI carries them; empty for a value type the native curve does not cover.</summary>
    internal ReadOnlySpan<FfiCurveKey> NativeKeys => _nativeKeys;

    /// <summary>
    /// Asks the engine for the scalar curve <paramref name="owner"/> holds. The
    /// call writes the key count and how the curve samples, and the keys when
    /// <paramref name="capacity"/> has room for them all; without the room it
    /// answers <see cref="StatusCode.InvalidArgument"/>.
    /// </summary>
    internal delegate StatusCode ScalarGetCall<TOwner>(
        TOwner owner,
        nint outKeys,
        uint capacity,
        nint outCount,
        nint outInterpolation,
        nint outPreExtrapolation,
        nint outPostExtrapolation
    );

    /// <summary>
    /// Read the scalar curve <paramref name="owner"/> holds in the engine: ask
    /// for the key count, then for the keys. A curve with keys is held to
    /// [0, 1] when <paramref name="normalized"/>; one without is empty.
    /// </summary>
    internal static unsafe Curve<float> ReadScalarNative<TOwner>(
        TOwner owner,
        ScalarGetCall<TOwner> getter,
        bool normalized,
        string failureMessage
    )
    {
        uint count = 0;
        byte interpolation = 0;
        byte pre = 0;
        byte post = 0;
        StatusCode status = getter(owner, 0, 0, (nint)(&count), (nint)(&interpolation), (nint)(&pre), (nint)(&post));
        if (status != StatusCode.InvalidArgument || count == 0)
            NativeErrors.ThrowIfFailed(status, failureMessage);
        var keys = new FfiCurveKey[checked((int)count)];
        if (count > 0)
        {
            fixed (FfiCurveKey* ptr = keys)
            {
                NativeErrors.ThrowIfFailed(
                    getter(
                        owner,
                        (nint)ptr,
                        count,
                        (nint)(&count),
                        (nint)(&interpolation),
                        (nint)(&pre),
                        (nint)(&post)
                    ),
                    failureMessage
                );
            }
        }
        // The curve may have changed since the first call, so the count is the
        // one written with the keys.
        return ReadScalarNative(
            keys.AsSpan(0, checked((int)count)),
            (CurveInterpolation)interpolation,
            (CurveExtrapolation)pre,
            (CurveExtrapolation)post,
            normalized && count > 0
        );
    }

    /// <summary>
    /// Read back a scalar curve from the C ABI keys and the interpolation and
    /// extrapolations it samples with, held to [0, 1] when
    /// <paramref name="normalized"/>.
    /// </summary>
    internal static Curve<float> ReadScalarNative(
        ReadOnlySpan<FfiCurveKey> native,
        CurveInterpolation interpolation,
        CurveExtrapolation preExtrapolation,
        CurveExtrapolation postExtrapolation,
        bool normalized
    )
    {
        var keys = new CurveKey<float>[native.Length];
        for (int i = 0; i < native.Length; i++)
        {
            FfiCurveKey key = native[i];
            keys[i] = ScalarKey(
                key.Time,
                key.Value.X,
                (key.Flags & FlagHasInTangent) != 0 ? key.InTangent.X : null,
                (key.Flags & FlagHasOutTangent) != 0 ? key.OutTangent.X : null,
                (key.Flags & FlagHasEase) != 0 ? new Ease(key.Ease) : null,
                (key.Flags & FlagHasInWeight) != 0 ? key.InWeight : null,
                (key.Flags & FlagHasOutWeight) != 0 ? key.OutWeight : null
            );
        }
        return new Curve<float>(keys, interpolation, normalized)
        {
            PreExtrapolation = preExtrapolation,
            PostExtrapolation = postExtrapolation,
        };
    }

    /// <summary>
    /// A scalar key from its parts. A key with either tangent carries both,
    /// the missing one as zero, and then no ease: the shapes a
    /// <see cref="CurveKey{T}"/> holds.
    /// </summary>
    private static CurveKey<float> ScalarKey(
        float time,
        float value,
        float? inTangent,
        float? outTangent,
        Ease? ease,
        float? inWeight,
        float? outWeight
    )
    {
        CurveKey<float> key;
        if (inTangent.HasValue || outTangent.HasValue)
            key = new CurveKey<float>(time, value, inTangent ?? 0f, outTangent ?? 0f);
        else if (ease is { } keyEase)
            key = new CurveKey<float>(time, value, keyEase);
        else
            key = new CurveKey<float>(time, value);
        return key with { InWeight = inWeight, OutWeight = outWeight };
    }

    private static float? ReadWeight(JsonElement key, string name) =>
        key.TryGetProperty(name, out JsonElement weight) && weight.ValueKind != JsonValueKind.Null
            ? weight.GetSingle()
            : null;

    private static CurveExtrapolation ReadExtrapolation(JsonElement element, string name) =>
        element.TryGetProperty(name, out JsonElement value)
            ? Enum.Parse<CurveExtrapolation>(value.GetString()!)
            : CurveExtrapolation.Clamp;
}
