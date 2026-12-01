using System.Buffers;
using System.Text.Json;

namespace Acacia.Engine.Tweening;

public readonly struct TweenEase
{
    private readonly string? _kind;
    private readonly Ease _builtIn;
    private readonly float _first;
    private readonly float _second;
    private readonly TweenCurveKey[]? _keys;
    private readonly TweenCurveInterpolation _interpolation;

    private TweenEase(string kind, float first, float second = 0)
    { _kind = kind; _first = first; _second = second; }
    private TweenEase(Ease ease) { _builtIn = ease; }
    private TweenEase(TweenCurve curve)
    { _kind = "curve"; _keys = curve.RetainKeys(); _interpolation = curve.Interpolation; }

    /// <summary>Set when this ease is one native can name by number alone.</summary>
    internal bool IsBuiltIn => _kind is null;
    internal Ease BuiltInKind => _builtIn;

    public static implicit operator TweenEase(Ease ease) => BuiltIn(ease);
    public static TweenEase BuiltIn(Ease ease)
    { TweenGuards.RequireEase(ease, nameof(ease)); return new(ease); }
    public static TweenEase Curve(TweenCurve curve)
    { ArgumentNullException.ThrowIfNull(curve); return new(curve); }

    public static TweenEase InBack(float overshoot) => Back("in_back", overshoot);
    public static TweenEase OutBack(float overshoot) => Back("out_back", overshoot);
    public static TweenEase InOutBack(float overshoot) => Back("in_out_back", overshoot);
    public static TweenEase InElastic(float amplitude, float period) => Elastic("in_elastic", amplitude, period);
    public static TweenEase OutElastic(float amplitude, float period) => Elastic("out_elastic", amplitude, period);
    public static TweenEase InOutElastic(float amplitude, float period) => Elastic("in_out_elastic", amplitude, period);

    private static TweenEase Back(string kind, float overshoot)
    {
        if (!float.IsFinite(overshoot) || overshoot < 0) throw TweenErrors.Create(TweenError.InvalidValue, nameof(overshoot));
        return new(kind, overshoot);
    }

    private static TweenEase Elastic(string kind, float amplitude, float period)
    {
        if (!float.IsFinite(amplitude) || amplitude <= 0) throw TweenErrors.Create(TweenError.InvalidValue, nameof(amplitude));
        if (!float.IsFinite(period) || period <= 0) throw TweenErrors.Create(TweenError.InvalidValue, nameof(period));
        return new(kind, amplitude, period);
    }

    public unsafe float Evaluate(float normalizedTime)
    {
        if (!float.IsFinite(normalizedTime)) throw TweenErrors.Create(TweenError.InvalidTime, nameof(normalizedTime));
        if (_kind is null) return EaseEvaluator.Evaluate(_builtIn, normalizedTime);
        var buffer = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(buffer)) Write(writer);
        float value = 0;
        fixed (byte* bytes = buffer.WrittenSpan)
            TweenLease.Check(NativeMethods.acacia_tween_ease_evaluate((IntPtr)bytes,
                checked((uint)buffer.WrittenCount), normalizedTime, (IntPtr)(&value)));
        return value;
    }

    internal void Write(Utf8JsonWriter writer)
    {
        writer.WriteStartObject();
        writer.WriteString("kind", _kind ?? "built_in");
        if (_kind is null) writer.WriteNumber("ease", (byte)_builtIn);
        else if (_kind == "curve")
        {
            writer.WriteNumber("interpolation", (byte)_interpolation);
            writer.WriteStartArray("keys");
            foreach (var key in _keys!)
            {
                writer.WriteStartArray();
                writer.WriteNumberValue(key.Time); writer.WriteNumberValue(key.Value);
                writer.WriteNumberValue(key.InTangent); writer.WriteNumberValue(key.OutTangent);
                writer.WriteEndArray();
            }
            writer.WriteEndArray();
        }
        else if (_kind.EndsWith("back", StringComparison.Ordinal)) writer.WriteNumber("overshoot", _first);
        else { writer.WriteNumber("amplitude", _first); writer.WriteNumber("period", _second); }
        writer.WriteEndObject();
    }
}
