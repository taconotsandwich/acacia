namespace Acacia.Engine.Mathematics;

/// <summary>Game-specific math helpers that complement System.MathF.</summary>
public static class AcaciaMath
{
    public const float Deg2Rad = MathF.PI / 180f;
    public const float Rad2Deg = 180f / MathF.PI;

    /// <summary>Linear interpolation between a and b, clamped to [0, 1].</summary>
    public static float Lerp(float a, float b, float t) => a + (b - a) * MathF.Max(0f, MathF.Min(1f, t));

    /// <summary>Linear interpolation between a and b, unclamped.</summary>
    public static float LerpUnclamped(float a, float b, float t) => a + (b - a) * t;

    /// <summary>Inverse linear interpolation: returns how far value is between a and b.</summary>
    public static float InverseLerp(float a, float b, float value)
    {
        if (MathF.Abs(b - a) < float.Epsilon)
            return 0f;
        return MathF.Max(0f, MathF.Min(1f, (value - a) / (b - a)));
    }

    /// <summary>Hermite interpolation (smooth ease-in / ease-out).</summary>
    public static float SmoothStep(float a, float b, float t)
    {
        t = MathF.Max(0f, MathF.Min(1f, (t - a) / (b - a)));
        return t * t * (3f - 2f * t);
    }

    /// <summary>Critically-damped spring smoothing toward a target.</summary>
    public static float SmoothDamp(
        float current,
        float target,
        ref float velocity,
        float smoothTime,
        float maxSpeed,
        float deltaTime
    )
    {
        smoothTime = MathF.Max(0.0001f, smoothTime);
        float omega = 2f / smoothTime;
        float x = omega * deltaTime;
        float exp = 1f / (1f + x + 0.48f * x * x + 0.235f * x * x * x);
        float change = current - target;
        float maxChange = maxSpeed * smoothTime;
        change = MathF.Max(-maxChange, MathF.Min(maxChange, change));
        float temp = (velocity + omega * change) * deltaTime;
        velocity = (velocity - omega * temp) * exp;
        float result = (current - change) + (change + temp) * exp;
        if ((target - current > 0f) == (result > target))
        {
            result = target;
            velocity = 0f;
        }
        return result;
    }

    /// <summary>Move value toward target by at most maxDelta per call.</summary>
    public static float MoveTowards(float current, float target, float maxDelta)
    {
        if (MathF.Abs(target - current) <= maxDelta)
            return target;
        return current + MathF.Sign(target - current) * maxDelta;
    }

    /// <summary>Move angle toward target, wrapping at 360 degrees.</summary>
    public static float MoveTowardsAngle(float current, float target, float maxDelta) =>
        MoveTowards(current, current + DeltaAngle(current, target), maxDelta);

    /// <summary>Shortest signed difference between two angles in degrees.</summary>
    public static float DeltaAngle(float current, float target)
    {
        float delta = Repeat(target - current, 360f);
        if (delta > 180f)
            delta -= 360f;
        return delta;
    }

    /// <summary>Lerp for angles (wraps correctly across 360).</summary>
    public static float LerpAngle(float a, float b, float t) => a + DeltaAngle(a, b) * MathF.Max(0f, MathF.Min(1f, t));

    /// <summary>Float modulo that always returns a positive result.</summary>
    public static float Repeat(float t, float length) => t - MathF.Floor(t / length) * length;

    /// <summary>Triangle wave: bounces between 0 and length.</summary>
    public static float PingPong(float t, float length)
    {
        t = Repeat(t, length * 2f);
        return length - MathF.Abs(t - length);
    }

    /// <summary>Epsilon-aware float equality.</summary>
    public static bool Approximately(float a, float b) =>
        MathF.Abs(b - a) < MathF.Max(1e-6f * MathF.Max(MathF.Abs(a), MathF.Abs(b)), float.Epsilon * 8f);
}
