#nullable enable

using System.Numerics;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal static class AudioGuards
{
    internal static void RequireNonNegative(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static void RequireNonNegative(double value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static void RequirePositive(float value, string name) =>
        RuntimeReferenceGuards.RequirePositive(value, name);

    internal static void RequireUnitRange(float value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        if (value is < 0f or > 1f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be between 0.0 and 1.0.");
    }

    internal static void RequireMasterVolume(float value, string name) => RequireUnitRange(value, name);

    internal static void RequirePan(float value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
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
        RuntimeReferenceGuards.RequireFinite(attenuation.MaxDistance, $"{name}.{nameof(AudioAttenuation.MaxDistance)}");
        if (attenuation.MaxDistance <= attenuation.MinDistance)
        {
            throw new ArgumentOutOfRangeException(
                $"{name}.{nameof(AudioAttenuation.MaxDistance)}",
                attenuation.MaxDistance,
                "Audio attenuation max distance must be greater than min distance."
            );
        }

        EnumGuards.ThrowIfUndefined(attenuation.Mode, $"{name}.{nameof(AudioAttenuation.Mode)}");
        if (attenuation.Curve is { Count: > 0 } curve)
        {
            if (attenuation.Mode != AudioAttenuationMode.Custom || curve.Count > 4096)
                throw new ArgumentException(
                    "Custom attenuation accepts at most 4096 points; built-in models accept none.",
                    name
                );
            float previous = -1f;
            foreach (AudioAttenuationPoint point in curve)
            {
                RequireNonNegative(point.Distance, name);
                RequireMasterVolume(point.Gain, name);
                if (point.Distance <= previous)
                    throw new ArgumentException("Attenuation distances must be strictly increasing.", name);
                previous = point.Distance;
            }
        }
        return attenuation;
    }

    internal static void RequirePlacement(AudioPlacement placement, string name)
    {
        if (placement.Kind is < AudioPlacement.KindAt2D or > AudioPlacement.KindAttached3D)
        {
            throw new ArgumentException(
                "Audio placement must be created via At2D, At3D, Attached2D, or Attached3D.",
                name
            );
        }
        if (placement.Kind == AudioPlacement.KindAt2D)
        {
            RuntimeReferenceGuards.RequireFiniteComponents(
                new Vector2(placement.Position.X, placement.Position.Y),
                name
            );
        }
        else if (placement.Kind == AudioPlacement.KindAt3D)
        {
            RuntimeReferenceGuards.RequireFiniteComponents(placement.Position, name);
        }
    }

    internal static void RequirePlayOptions(in AudioPlayOptions options, string name)
    {
        if (options.Placement is { } placement)
            RequirePlacement(placement, $"{name}.{nameof(AudioPlayOptions.Placement)}");
        options.Listeners?.Validate();
        options.Concurrency?.CopyNames();
        options.TimeStretch?.Validate();
        if (
            options.Spatializer is { } spatializer
            && (
                string.IsNullOrWhiteSpace(spatializer.Name)
                || System.Text.Encoding.UTF8.GetByteCount(spatializer.Name) > 256
            )
        )
            throw new ArgumentException(
                "Spatializer must name a registered renderer using at most 256 UTF-8 bytes.",
                name
            );
        if (options.StartAt.HasValue && options.Quantize.HasValue)
            throw new ArgumentException("Choose either a start time or quantization.", name);
        if (options.Quantize is { } quantization)
            AudioClock.Validate(quantization);
        options.Cone?.Validate();
        options.Occlusion?.Validate();
        if (options.Volume is { } volume)
            RequireNonNegative(volume, $"{name}.{nameof(AudioPlayOptions.Volume)}");
        if (options.PlaybackRate is { } playbackRate)
            RequirePositive(playbackRate, $"{name}.{nameof(AudioPlayOptions.PlaybackRate)}");
        if (options.Pan is { } pan)
            RequirePan(pan, $"{name}.{nameof(AudioPlayOptions.Pan)}");
        if (options.StartTime is { } startTime)
            RequireNonNegative(startTime, $"{name}.{nameof(AudioPlayOptions.StartTime)}");
        if (options.LoopRegion is { } loop && loop.Start >= loop.End)
            throw new ArgumentOutOfRangeException(name, "Loop region must be nonempty.");
        if (options.MarkerPositions is { } markers)
        {
            if (markers.Count > 4096)
                throw new ArgumentException("A voice supports at most 4096 markers.", name);
            foreach (float marker in markers)
                RequireNonNegative(marker, $"{name}.{nameof(AudioPlayOptions.MarkerPositions)}");
        }
        if (options.FadeIn is { } fade)
            RequireFade(fade, $"{name}.{nameof(AudioPlayOptions.FadeIn)}");
        if (options.Attenuation is { } attenuation)
            RequireAttenuation(attenuation, $"{name}.{nameof(AudioPlayOptions.Attenuation)}");
    }

    internal static void RequireSourceData(in FfiAudioSource data, string name)
    {
        RequireNonNegative(data.Volume, $"{name}.{nameof(FfiAudioSource.Volume)}");
        RequirePositive(data.PlaybackRate, $"{name}.{nameof(FfiAudioSource.PlaybackRate)}");
        new AudioTimeStretchOptions(
            data.Tempo,
            data.TransposeSemitones,
            (AudioTimeStretchQuality)data.TimeStretchQuality
        ).Validate();
        RequirePan(data.Pan, $"{name}.{nameof(FfiAudioSource.Pan)}");
        RequireAttenuation(
            new AudioAttenuation
            {
                MinDistance = data.MinDistance,
                MaxDistance = data.MaxDistance,
                Mode = (AudioAttenuationMode)data.FalloffModel,
            },
            $"{name}.Attenuation"
        );
        RequireBoolByte(data.ConeEnabled, $"{name}.ConeEnabled");
        if (data.ConeEnabled != 0)
            new AudioCone
            {
                InnerAngle = data.ConeInnerAngle,
                OuterAngle = data.ConeOuterAngle,
                OuterGain = data.ConeOuterGain,
            }.Validate();
        new AudioOcclusion { Occlusion = data.Occlusion, Obstruction = data.Obstruction }.Validate();
        RequireBoolByte(data.Looping, $"{name}.{nameof(FfiAudioSource.Looping)}");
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
