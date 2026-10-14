using System.Runtime.InteropServices;

namespace Acacia.Engine.Tweening;

public enum TweenCurveInterpolation : byte { Linear, CubicHermite }

public readonly record struct TweenCurveKey(float Time, float Value, float InTangent, float OutTangent);

public sealed class TweenCurve : IDisposable
{
    private readonly TweenCurveLease _lease;
    internal readonly TweenCurveKey[] Keys;
    public TweenCurveInterpolation Interpolation { get; }

    private TweenCurve(TweenCurveKey[] keys, TweenCurveInterpolation interpolation, IntPtr pointer)
    { Keys = keys; Interpolation = interpolation; _lease = new(pointer); }

    public static unsafe TweenCurve Create(ReadOnlySpan<TweenCurveKey> keys, TweenCurveInterpolation interpolation)
    {
        TweenErrors.RequireEnum(interpolation, nameof(interpolation));
        if (keys.Length < 2 || keys.Length > 65_536) throw TweenErrors.Create(TweenError.InvalidValue, nameof(keys));
        // Freeze caller storage before validating/transferring it to native ownership.
        var copy = keys.ToArray();
        var native = new FfiTweenCurveKey[copy.Length];
        for (int i = 0; i < copy.Length; i++)
            native[i] = new() { Time = copy[i].Time, Value = copy[i].Value,
                InTangent = copy[i].InTangent, OutTangent = copy[i].OutTangent };
        IntPtr pointer = IntPtr.Zero;
        fixed (FfiTweenCurveKey* data = native)
        {
            StatusCode status = NativeMethods.acacia_tween_curve_create((IntPtr)data,
                (uint)native.Length, (byte)interpolation, (IntPtr)(&pointer));
            if (status == StatusCode.InvalidArgument)
                throw TweenErrors.Create(TweenError.InvalidValue, "Curve keys must be finite, strictly ordered from time 0 to 1, and have finite segment extrema.", nameof(keys));
            TweenLease.Check(status);
        }
        return new(copy, interpolation, pointer);
    }

    public static TweenCurve Bake(Func<float, float> function, int sampleCount)
    {
        ArgumentNullException.ThrowIfNull(function);
        if (sampleCount < 2 || sampleCount > 65_536) throw TweenErrors.Create(TweenError.InvalidValue, nameof(sampleCount));
        var keys = new TweenCurveKey[sampleCount];
        for (int i = 0; i < keys.Length; i++)
        {
            float t = (float)i / (sampleCount - 1);
            keys[i] = new(t, function(t), 0, 0);
        }
        return Create(keys, TweenCurveInterpolation.Linear);
    }

    public float Evaluate(float normalizedTime)
    {
        if (!float.IsFinite(normalizedTime)) throw TweenErrors.Create(TweenError.InvalidTime, nameof(normalizedTime));
        return _lease.Evaluate(normalizedTime);
    }

    internal TweenCurveKey[] RetainKeys()
    {
        ObjectDisposedException.ThrowIf(_lease.IsClosed, this);
        return Keys;
    }

    public void Dispose() => _lease.Dispose();
}

internal sealed class TweenCurveLease : SafeHandle
{
    internal TweenCurveLease(IntPtr pointer) : base(IntPtr.Zero, true) => SetHandle(pointer);
    public override bool IsInvalid => handle == IntPtr.Zero;
    protected override bool ReleaseHandle() => NativeMethods.acacia_tween_curve_release(handle) == StatusCode.Ok;

    internal unsafe float Evaluate(float time)
    {
        bool retained = false;
        try
        {
            DangerousAddRef(ref retained);
            float value = 0;
            TweenLease.Check(NativeMethods.acacia_tween_curve_evaluate(DangerousGetHandle(), time, (IntPtr)(&value)));
            return value;
        }
        finally { if (retained) DangerousRelease(); }
    }
}
