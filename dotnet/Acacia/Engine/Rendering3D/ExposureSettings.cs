#nullable enable
using Acacia.Engine.Rendering;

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

    private readonly float? _ev100;
    private readonly float? _minEv100;
    private readonly float? _maxEv100;
    private readonly float? _darkToLightSpeed;
    private readonly float? _lightToDarkSpeed;
    private readonly float? _lowPercent;
    private readonly float? _highPercent;

    /// <summary>
    /// How the camera exposes its image: at <see cref="Ev100"/> when Fixed, from what it measured in the frames before
    /// when Automatic, or from its lens aperture, <see cref="Camera3D.ShutterTime"/> and <see cref="Camera3D.Iso"/>
    /// when Physical. Null takes the project's <see cref="AcaciaRenderPipelineAsset.DefaultCamera3DExposureMode"/>.
    /// </summary>
    public ExposureMode? Mode { get; init; }

    /// <summary>The EV100 the camera exposes at in Fixed mode, and starts from in Automatic mode.</summary>
    public float Ev100
    {
        get => _ev100 ?? DefaultEv100;
        init => _ev100 = Unset.Store(value, DefaultEv100);
    }

    /// <summary>Stops added to the exposure in every mode. Positive values brighten the image.</summary>
    public float Compensation { get; init; }

    /// <summary>The darkest EV100 Automatic exposure goes to.</summary>
    public float MinEv100
    {
        get => _minEv100 ?? DefaultMinEv100;
        init => _minEv100 = Unset.Store(value, DefaultMinEv100);
    }

    /// <summary>The brightest EV100 Automatic exposure goes to.</summary>
    public float MaxEv100
    {
        get => _maxEv100 ?? DefaultMaxEv100;
        init => _maxEv100 = Unset.Store(value, DefaultMaxEv100);
    }

    /// <summary>
    /// How fast Automatic exposure follows a view that gets brighter: the share of the way it closes each second is 1
    /// - e^-speed.
    /// </summary>
    public float DarkToLightSpeed
    {
        get => _darkToLightSpeed ?? DefaultDarkToLightSpeed;
        init => _darkToLightSpeed = Unset.Store(value, DefaultDarkToLightSpeed);
    }

    /// <summary>
    /// How fast Automatic exposure follows a view that gets darker, as <see cref="DarkToLightSpeed"/>.
    /// </summary>
    public float LightToDarkSpeed
    {
        get => _lightToDarkSpeed ?? DefaultLightToDarkSpeed;
        init => _lightToDarkSpeed = Unset.Store(value, DefaultLightToDarkSpeed);
    }

    /// <summary>Which part of the view Automatic exposure meters.</summary>
    public ExposureMetering Metering { get; init; }

    /// <summary>The share of the darkest points Automatic exposure leaves out of its average, in percent.</summary>
    public float LowPercent
    {
        get => _lowPercent ?? DefaultLowPercent;
        init => _lowPercent = Unset.Store(value, DefaultLowPercent);
    }

    /// <summary>
    /// The share of the points, counted from the darkest, that Automatic exposure averages up to, in percent; the
    /// brighter rest is left out.
    /// </summary>
    public float HighPercent
    {
        get => _highPercent ?? DefaultHighPercent;
        init => _highPercent = Unset.Store(value, DefaultHighPercent);
    }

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

    internal static ExposureSettings FromNative(FfiCamera3D data) =>
        new()
        {
            Mode = data.HasExposureMode != 0 ? data.ExposureMode : null,
            Ev100 = data.ExposureEv100,
            Compensation = data.ExposureCompensation,
            MinEv100 = data.ExposureMinEv100,
            MaxEv100 = data.ExposureMaxEv100,
            DarkToLightSpeed = data.ExposureDarkToLightSpeed,
            LightToDarkSpeed = data.ExposureLightToDarkSpeed,
            Metering = data.ExposureMetering,
            LowPercent = data.ExposureLowPercent,
            HighPercent = data.ExposureHighPercent,
        };

    internal void WriteTo(ref FfiCamera3D data)
    {
        data.ExposureMode = Mode ?? default;
        data.HasExposureMode = Mode.HasValue ? (byte)1 : (byte)0;
        data.ExposureEv100 = Ev100;
        data.ExposureCompensation = Compensation;
        data.ExposureMinEv100 = MinEv100;
        data.ExposureMaxEv100 = MaxEv100;
        data.ExposureDarkToLightSpeed = DarkToLightSpeed;
        data.ExposureLightToDarkSpeed = LightToDarkSpeed;
        data.ExposureMetering = Metering;
        data.ExposureLowPercent = LowPercent;
        data.ExposureHighPercent = HighPercent;
    }

    internal void Validate(string name)
    {
        if (Mode is { } mode)
            EnumGuards.ThrowIfUndefined(mode, $"{name}.{nameof(Mode)}");
        EnumGuards.ThrowIfUndefined(Metering, $"{name}.{nameof(Metering)}");
        RuntimeReferenceGuards.RequireFinite(Ev100, $"{name}.{nameof(Ev100)}");
        RuntimeReferenceGuards.RequireFinite(Compensation, $"{name}.{nameof(Compensation)}");
        RuntimeReferenceGuards.RequireFinite(MinEv100, $"{name}.{nameof(MinEv100)}");
        RuntimeReferenceGuards.RequireFinite(MaxEv100, $"{name}.{nameof(MaxEv100)}");
        RuntimeReferenceGuards.RequireNonNegative(DarkToLightSpeed, $"{name}.{nameof(DarkToLightSpeed)}");
        RuntimeReferenceGuards.RequireNonNegative(LightToDarkSpeed, $"{name}.{nameof(LightToDarkSpeed)}");
        RequirePercent(LowPercent, $"{name}.{nameof(LowPercent)}");
        RequirePercent(HighPercent, $"{name}.{nameof(HighPercent)}");
    }

    private static void RequirePercent(float value, string name)
    {
        if (!(value >= 0f && value <= 100f))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and in [0, 100].");
    }
}
