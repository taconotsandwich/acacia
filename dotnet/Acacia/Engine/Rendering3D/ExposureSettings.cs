#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>A 3D camera's authored or zone-resolved exposure settings.</summary>
public readonly record struct ExposureSettings
{
    private const float DefaultEv100 = 15.0f;
    private const float DefaultMinEv100 = -4.0f;
    private const float DefaultMaxEv100 = 18.0f;
    private const float DefaultDarkToLightSpeed = 3.0f;
    private const float DefaultLightToDarkSpeed = 1.0f;
    private const float DefaultLowPercent = 10.0f;
    private const float DefaultHighPercent = 90.0f;
    private const float MeterStops = 3.0f;
    private const float MaxAdaptationStep = 1.0f / 30.0f;

    public ExposureSettings() { }

    public global::Acacia.Engine.Rendering3D.ExposureMode? Mode { get; init; } = null;
    public float Ev100 { get; init; } = DefaultEv100;
    public float Compensation { get; init; } = 0.0f;
    public float MinEv100 { get; init; } = DefaultMinEv100;
    public float MaxEv100 { get; init; } = DefaultMaxEv100;
    public float DarkToLightSpeed { get; init; } = DefaultDarkToLightSpeed;
    public float LightToDarkSpeed { get; init; } = DefaultLightToDarkSpeed;
    public ExposureMetering Metering { get; init; } = ExposureMetering.Average;
    public float LowPercent { get; init; } = DefaultLowPercent;
    public float HighPercent { get; init; } = DefaultHighPercent;

    public static float Ev100FromApertureShutterIso(float aperture, float shutterTime, float iso) =>
        MathF.Log2(aperture * aperture / shutterTime * 100.0f / iso);

    public float ExposureMultiplierAt(float ev100) => MathF.Pow(2.0f, Compensation) / (1.2f * MathF.Pow(2.0f, ev100));

    public (float Min, float Max) Ev100Range()
    {
        float low = float.IsFinite(MinEv100) ? MinEv100 : DefaultMinEv100;
        float high = float.IsFinite(MaxEv100) ? MaxEv100 : DefaultMaxEv100;
        return (MathF.Min(low, high), MathF.Max(low, high));
    }

    public (float Low, float High) MeteredFractions()
    {
        static float Fraction(float percent, float fallback) =>
            Math.Clamp(float.IsFinite(percent) ? percent : fallback, 0.0f, 100.0f) / 100.0f;

        float low = Fraction(LowPercent, DefaultLowPercent);
        float high = Fraction(HighPercent, DefaultHighPercent);
        return (MathF.Min(low, high), MathF.Max(low, high));
    }

    public float AutomaticTargetEv100(float log2Luminance)
    {
        (float low, float high) = Ev100Range();
        if (float.IsNaN(log2Luminance))
            return low;
        return Math.Clamp(log2Luminance + MeterStops, low, high);
    }

    public float AdaptedEv100(float? current, float target, float dt)
    {
        if (current is not { } currentValue || !float.IsFinite(currentValue))
            return target;

        float speed = target > currentValue ? DarkToLightSpeed : LightToDarkSpeed;
        float clampedDt = float.IsFinite(dt) ? Math.Clamp(dt, 0.0f, MaxAdaptationStep) : 0.0f;
        float clampedSpeed = float.IsFinite(speed) ? MathF.Max(0.0f, speed) : 0.0f;
        return currentValue + (target - currentValue) * (1.0f - MathF.Exp(-clampedDt * clampedSpeed));
    }
}
