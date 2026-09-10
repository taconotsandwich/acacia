#nullable enable

using System.Numerics;

namespace Acacia.Engine;

internal static class AudioGuards
{
    internal static void RequireFinite(float value, string name)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite.");
    }

    internal static void RequireFinite(double value, string name)
    {
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite.");
    }

    internal static void RequireFinite(Vector2 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite components.");
    }

    internal static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name, value, $"{name} must contain only finite components.");
    }

    internal static void RequireNonNegative(float value, string name)
    {
        RequireFinite(value, name);
        if (value < 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be non-negative.");
    }

    internal static void RequireNonNegative(double value, string name)
    {
        RequireFinite(value, name);
        if (value < 0.0)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be non-negative.");
    }

    internal static void RequirePositive(float value, string name)
    {
        RequireFinite(value, name);
        if (value <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be positive.");
    }

    internal static void RequireMasterVolume(float value, string name)
    {
        RequireFinite(value, name);
        if (value is < 0f or > 1f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be between 0.0 and 1.0.");
    }

    internal static void RequirePan(float value, string name)
    {
        RequireFinite(value, name);
        if (value is < -1f or > 1f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be between -1.0 and 1.0.");
    }

    internal static uint SecondsToMilliseconds(float seconds, string name)
    {
        RequireNonNegative(seconds, name);

        double milliseconds = Math.Round(seconds * 1000.0);
        if (milliseconds > uint.MaxValue)
            throw new ArgumentOutOfRangeException(name, seconds, $"{name} is too large to encode as milliseconds.");

        return (uint)milliseconds;
    }

    internal static void RequireFade(AudioFade fade, string name)
    {
        _ = SecondsToMilliseconds(fade.Seconds, name);
        EnumGuards.ThrowIfUndefined(fade.Shape, name);
    }

    internal static AudioAttenuation RequireAttenuation(AudioAttenuation attenuation, string name)
    {
        RequirePositive(attenuation.MinDistance, $"{name}.{nameof(AudioAttenuation.MinDistance)}");
        RequireFinite(attenuation.MaxDistance, $"{name}.{nameof(AudioAttenuation.MaxDistance)}");
        if (attenuation.MaxDistance <= attenuation.MinDistance)
        {
            throw new ArgumentOutOfRangeException(
                $"{name}.{nameof(AudioAttenuation.MaxDistance)}",
                attenuation.MaxDistance,
                "Audio attenuation max distance must be greater than min distance.");
        }

        EnumGuards.ThrowIfUndefined(attenuation.Mode, $"{name}.{nameof(AudioAttenuation.Mode)}");
        return attenuation;
    }

    internal static void RequirePlayOptions(in AudioPlayOptions options, string name)
    {
        if (options.Spatializer is { } spatializer &&
            (string.IsNullOrWhiteSpace(spatializer.Name) || System.Text.Encoding.UTF8.GetByteCount(spatializer.Name) > 256))
            throw new ArgumentException("Spatializer must name a registered renderer using at most 256 UTF-8 bytes.", name);
        if (options.StartAtDspSample.HasValue && options.Quantize.HasValue)
            throw new ArgumentException("Choose either a DSP start sample or quantization.", name);
        if (options.Quantize is { } quantization)
            AudioClock.Validate(quantization, options.QuantizeBeatMultiple ?? 1);
        options.Cone?.Validate();
        options.Occlusion?.Validate();
        if (options.Volume is { } volume)
            RequireNonNegative(volume, $"{name}.{nameof(AudioPlayOptions.Volume)}");
        if (options.Pitch is { } pitch)
            RequirePositive(pitch, $"{name}.{nameof(AudioPlayOptions.Pitch)}");
        if (options.Pan is { } pan)
            RequirePan(pan, $"{name}.{nameof(AudioPlayOptions.Pan)}");
        if (options.StartTime is { } startTime)
            RequireNonNegative(startTime, $"{name}.{nameof(AudioPlayOptions.StartTime)}");
        if (options.FadeIn is { } fade)
            RequireFade(fade, $"{name}.{nameof(AudioPlayOptions.FadeIn)}");
        if (options.Attenuation is { } attenuation)
            RequireAttenuation(attenuation, $"{name}.{nameof(AudioPlayOptions.Attenuation)}");
    }

    internal static void RequireSourceData(in FfiAudioSource data, string name)
    {
        RequireNonNegative(data.Volume, $"{name}.{nameof(FfiAudioSource.Volume)}");
        RequirePositive(data.Pitch, $"{name}.{nameof(FfiAudioSource.Pitch)}");
        RequirePan(data.Pan, $"{name}.{nameof(FfiAudioSource.Pan)}");
        RequireAttenuation(
            new AudioAttenuation
            {
                MinDistance = data.MinDistance,
                MaxDistance = data.MaxDistance,
                Mode = (AudioAttenuationMode)data.FalloffModel,
            },
            $"{name}.Attenuation");
        RequireBoolByte(data.ConeEnabled, $"{name}.ConeEnabled");
        if (data.ConeEnabled != 0)
            new AudioCone { InnerAngle = data.ConeInnerAngle, OuterAngle = data.ConeOuterAngle, OuterGain = data.ConeOuterGain }.Validate();
        new AudioOcclusion { Occlusion = data.Occlusion, Obstruction = data.Obstruction }.Validate();
        RequireBoolByte(data.LoopEnabled, $"{name}.{nameof(FfiAudioSource.LoopEnabled)}");
        RequireBoolByte(data.IsPlaying, $"{name}.{nameof(FfiAudioSource.IsPlaying)}");
    }

    internal static bool ReadBoolByte(byte value, string name)
    {
        RequireBoolByte(value, name);
        return value != 0;
    }

    internal static void RequireBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be 0 or 1.");
    }
}
