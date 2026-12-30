using Acacia.Engine.Curves;

namespace Acacia.Engine.Cameras;

/// <summary>
/// Two-slot continuous-at-interruption blend state machine shared by 2D and 3D camera blends.
/// </summary>
internal sealed class CameraBlendCore<TState>
{
    private readonly CameraStateGuard<TState> _requireState;
    private readonly CameraStateEquals<TState> _statesEqual;
    private readonly CameraStateLerp<TState> _lerp;

    private TState _from;
    private TState _target;
    private TState _output;
    private float _duration;
    private Ease _ease;
    private float _elapsed;
    private bool _blending;
    private bool _initialized;

    internal CameraBlendCore(
        TState initial,
        CameraStateGuard<TState> requireState,
        CameraStateEquals<TState> statesEqual,
        CameraStateLerp<TState> lerp
    )
    {
        _from = initial;
        _target = initial;
        _output = initial;
        _requireState = requireState;
        _statesEqual = statesEqual;
        _lerp = lerp;
    }

    internal TState Output => _output;

    internal bool IsBlending => _blending;

    internal float Progress => !_blending || _duration <= 0f ? 1f : Math.Clamp(_elapsed / _duration, 0f, 1f);

    internal TState Target => _target;

    internal void Snap(in TState state)
    {
        _requireState(in state, nameof(state));
        _from = state;
        _target = state;
        _output = state;
        _elapsed = 0f;
        _blending = false;
        _initialized = true;
    }

    internal void SetTarget(in TState target, float duration, Ease ease)
    {
        _requireState(in target, nameof(target));
        CinemachineGuards.RequireBlendDuration(duration, nameof(duration));
        CinemachineGuards.RequireEase(ease, nameof(ease));

        if (!_initialized)
        {
            _duration = duration;
            _ease = ease;
            Snap(in target);
            return;
        }

        if (_statesEqual(in target, in _target))
        {
            _duration = duration;
            _ease = ease;
            return;
        }

        _from = _output;
        _target = target;
        _duration = duration;
        _ease = ease;
        _elapsed = 0f;
        _blending = true;

        if (_duration <= 0f)
        {
            _output = _target;
            _blending = false;
        }
    }

    internal void Retarget(in TState target)
    {
        _requireState(in target, nameof(target));

        if (!_initialized)
        {
            Snap(in target);
            return;
        }

        _target = target;
        if (!_blending)
        {
            _from = target;
            _output = target;
        }
    }

    internal TState Advance(float dt)
    {
        CinemachineGuards.RequireDeltaTime(dt, nameof(dt));

        if (!_initialized)
            return _output;

        if (!_blending)
        {
            _output = _target;
            return _output;
        }

        if (_duration <= 0f)
        {
            _output = _target;
            _blending = false;
            return _output;
        }

        _elapsed += dt;
        float t = Math.Clamp(_elapsed / _duration, 0f, 1f);
        float eased = _ease.Evaluate(t);
        if (float.IsInfinity(eased))
            eased = float.IsPositiveInfinity(eased) ? float.MaxValue : -float.MaxValue;
        _output = _lerp(in _from, in _target, eased);

        if (t >= 1f)
        {
            _blending = false;
            _output = _target;
        }

        return _output;
    }
}

/// <summary>
/// Saturating interpolation helpers shared by 2D and 3D camera state blending.
/// Explicit endpoints stay strict; finite easing overshoot saturates to each field's valid range.
/// </summary>
internal static class CameraBlendCore
{
    // Smallest positive normal float (matches Rust f32::MIN_POSITIVE).
    internal static readonly float MinPositiveNormal = BitConverter.UInt32BitsToSingle(0x0080_0000u);

    // Largest float strictly less than MathF.PI (matches Rust core::f32::consts::PI.next_down()).
    internal static readonly float MaxFieldOfView = MathF.BitDecrement(MathF.PI);

    // Largest float strictly less than float.MaxValue so FarClip can stay beyond NearClip.
    internal static readonly float MaxNearClip = MathF.BitDecrement(float.MaxValue);

    internal static float LerpFinite(float a, float b, float t)
    {
        double value = LerpDouble(a, b, t);
        return (float)Math.Clamp(value, -float.MaxValue, float.MaxValue);
    }

    internal static float LerpPositive(float a, float b, float t, float maxValue = float.MaxValue)
    {
        double minValue = MathF.Min(MinPositiveNormal, MathF.Min(a, b));
        double value = LerpDouble(a, b, t);
        return (float)Math.Clamp(value, minValue, maxValue);
    }

    internal static (float NearClip, float FarClip) LerpClipPlanes(
        float aNear,
        float aFar,
        float bNear,
        float bFar,
        float t
    )
    {
        double minNear = MathF.Min(MinPositiveNormal, MathF.Min(aNear, bNear));
        double rawNear = LerpDouble(aNear, bNear, t);
        double rawFar = LerpDouble(aFar, bFar, t);
        float near = (float)Math.Clamp(rawNear, minNear, MaxNearClip);
        float far = (float)Math.Clamp(rawFar, minNear, float.MaxValue);
        if (far > near)
            return (near, far);

        if (rawFar <= rawNear)
        {
            if (aFar == bFar)
            {
                far = aFar;
                near = MathF.BitDecrement(far);
                return (near, far);
            }

            double gapA = (double)aFar - aNear;
            double gapB = (double)bFar - bNear;
            double gapDelta = gapA - gapB;
            if (gapDelta != 0.0)
            {
                double tCross = gapA / gapDelta;
                double crossing = (double)aNear + ((double)bNear - aNear) * tCross;
                near = (float)Math.Clamp(crossing, minNear, MaxNearClip);
            }
        }

        far = MathF.BitIncrement(near);
        return (near, far);
    }

    private static double LerpDouble(float a, float b, float t) => (double)a + ((double)b - a) * t;
}
