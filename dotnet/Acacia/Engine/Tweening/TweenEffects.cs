using System.Numerics;
using System.Text.Json;

namespace Acacia.Engine.Tweening;

public readonly record struct TweenShakeSettings(float Frequency, float Damping, uint Seed);
public readonly record struct TweenPunchSettings(float Frequency, float Damping);

public static class TweenEffects
{
    public static TweenClip Shake<T>(TweenTarget<T> target, T amplitude, double durationSeconds,
        TweenShakeSettings settings) where T : unmanaged
        => TweenClip.CreateEffect(target, amplitude, durationSeconds,
            new(0, settings.Frequency, settings.Damping, settings.Seed));

    public static TweenClip Punch<T>(TweenTarget<T> target, T amplitude, double durationSeconds,
        TweenPunchSettings settings) where T : unmanaged
        => TweenClip.CreateEffect(target, amplitude, durationSeconds,
            new(1, settings.Frequency, settings.Damping, null));
}

internal readonly record struct TweenEffect(byte Kind, float Frequency, float Damping, uint? Seed)
{
    internal void Validate<T>(double duration) where T : unmanaged
    {
        if (typeof(T) != typeof(float) && typeof(T) != typeof(Vector2)
            && typeof(T) != typeof(Vector3) && typeof(T) != typeof(Vector4)
            && typeof(T) != typeof(Mathematics.Color))
            throw TweenErrors.Create(TweenError.TypeMismatch, "Effects support scalar, vector, and color targets.");
        TweenSettings.RequireTime(duration, nameof(duration));
        if (!float.IsFinite(Frequency) || Frequency <= 0 || !float.IsFinite(Damping) || Damping < 0
            || !double.IsFinite(Frequency * duration) || !double.IsFinite(Damping * duration))
            throw TweenErrors.Create(TweenError.InvalidValue, nameof(Frequency), "Effect frequency must be positive; damping must be nonnegative and finite.");
    }

    internal void Write(Utf8JsonWriter writer)
    {
        writer.WriteStartObject("effect");
        writer.WriteNumber("kind", Kind);
        writer.WriteNumber("frequency", Frequency);
        writer.WriteNumber("damping", Damping);
        if (Seed is { } seed) writer.WriteNumber("seed", seed);
        writer.WriteEndObject();
    }
}
