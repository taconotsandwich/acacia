namespace Acacia.Engine.Tweening;

public static class TweenMath
{
    public const float Deg2Rad = MathF.PI / 180f;
    public const float Rad2Deg = 180f / MathF.PI;

    public static float Lerp(float a, float b, float t)
        => a + (b - a) * Math.Clamp(t, 0f, 1f);

    public static float InverseLerp(float a, float b, float value)
    {
        if (MathF.Abs(b - a) < float.Epsilon) return 0f;
        return Math.Clamp((value - a) / (b - a), 0f, 1f);
    }

    public static float LerpUnclamped(float a, float b, float t)
        => a + (b - a) * t;

    public static float Remap(float inMin, float inMax, float outMin, float outMax, float value)
        => Lerp(outMin, outMax, InverseLerp(inMin, inMax, value));
}
