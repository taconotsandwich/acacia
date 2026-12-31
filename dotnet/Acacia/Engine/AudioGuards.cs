#nullable enable

using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal static class AudioGuards
{
    /// <summary>
    /// Refuses an argument the Rust twin refuses with <see cref="AudioError.InvalidParameter"/>: the same
    /// <paramref name="name"/> and <paramref name="reason"/> as the Rust check.
    /// </summary>
    internal static void RequireParameter(bool valid, string name, string reason)
    {
        if (!valid)
            throw AudioException.InvalidParameter(name, reason);
    }

    /// <summary>
    /// Refuses an argument the Rust twin refuses with <see cref="AudioError.InvalidEvent"/>: the same message as the
    /// Rust check.
    /// </summary>
    internal static void RequireEvent(bool valid, string message)
    {
        if (!valid)
            throw AudioException.InvalidEvent(message);
    }

    /// <summary>
    /// Refuses an argument the Rust twin refuses with <see cref="AudioError.InvalidGraph"/>: the same message as the
    /// Rust check.
    /// </summary>
    internal static void RequireGraph(bool valid, string message)
    {
        if (!valid)
            throw AudioException.InvalidGraph(message);
    }

    /// <summary>The audio device's check of a value that must be finite and at least zero.</summary>
    internal static void RequireNonNegativeParameter(float value, string name) =>
        RequireParameter(float.IsFinite(value) && value >= 0f, name, "must be non-negative and finite");

    /// <summary>The audio device's check of a value that must be finite and at least zero.</summary>
    internal static void RequireNonNegativeParameter(double value, string name) =>
        RequireParameter(double.IsFinite(value) && value >= 0.0, name, "must be non-negative and finite");

    /// <summary>The audio device's check of a value that must be finite and above zero.</summary>
    internal static void RequirePositiveParameter(float value, string name) =>
        RequireParameter(float.IsFinite(value) && value > 0f, name, "must be positive and finite");

    /// <summary>The audio device's check of a pan.</summary>
    internal static void RequirePanParameter(float value) =>
        RequireParameter(
            float.IsFinite(value) && value is >= -1f and <= 1f,
            "pan",
            "must be finite and in the range -1..=1"
        );

    /// <summary>The audio device's check of a loop region, short of the clip length it cannot see here.</summary>
    internal static void RequireLoopRegion(AudioLoopRegion loop) =>
        RequireParameter(
            loop.Start < loop.End,
            "loop region",
            "must be a non-empty source-frame range within the clip"
        );

    /// <summary>
    /// The milliseconds of a fade whose length Rust checks where it takes the fade: a negative or non-finite length
    /// is refused as Rust's fade check refuses it. An undefined shape, which Rust cannot hold, and a length past the
    /// milliseconds the native call carries, which Rust saturates, stay argument errors.
    /// </summary>
    internal static uint FadeMilliseconds(AudioFade fade, string name)
    {
        RequireParameter(
            float.IsFinite(fade.Seconds) && fade.Seconds >= 0f,
            "seconds",
            "must be finite and non-negative"
        );
        EnumGuards.ThrowIfUndefined(fade.Shape, name);
        return SecondsToMilliseconds(fade.Seconds, name);
    }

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
        RequireParameter(IsFinitePosition(placement), "position", "must be finite");
    }

    /// <summary>Whether a placement at a point names a finite point; an attached placement names none.</summary>
    internal static bool IsFinitePosition(AudioPlacement placement) =>
        placement.Kind switch
        {
            AudioPlacement.KindAt2D => float.IsFinite(placement.Position.X) && float.IsFinite(placement.Position.Y),
            AudioPlacement.KindAt3D => float.IsFinite(placement.Position.X)
                && float.IsFinite(placement.Position.Y)
                && float.IsFinite(placement.Position.Z),
            _ => true,
        };

    internal static void RequirePlayOptions(in AudioPlayOptions options, string name)
    {
        if (options.Placement is { } placement)
            RequirePlacement(placement, $"{name}.{nameof(AudioPlayOptions.Placement)}");
        options.Listeners?.Validate();
        options.Concurrency?.CopyNames();
        options.TimeStretch?.Validate();
        // Rust finds no registered spatializer under an empty or overlong name.
        if (options.Spatializer is { } spatializer)
            RequireParameter(
                !string.IsNullOrWhiteSpace(spatializer.Name)
                    && System.Text.Encoding.UTF8.GetByteCount(spatializer.Name) <= 256,
                "spatializer",
                "must name a registered spatializer with its build feature enabled"
            );
        RequireParameter(
            !(options.StartAt.HasValue && options.Quantize.HasValue),
            "quantize",
            "cannot combine start_at and quantize"
        );
        if (options.Quantize is { } quantization)
            AudioClock.Validate(quantization);
        options.Cone?.Validate();
        options.Occlusion?.Validate();
        if (options.Volume is { } volume)
            RequireNonNegativeParameter(volume, "volume");
        if (options.PlaybackRate is { } playbackRate)
            RequirePositiveParameter(playbackRate, "playback_rate");
        if (options.Pan is { } pan)
            RequirePanParameter(pan);
        if (options.StartTime is { } startTime)
            RequireNonNegativeParameter(startTime, "start_time");
        if (options.LoopRegion is { } loop)
            RequireLoopRegion(loop);
        if (options.MarkerPositions is { } markers)
        {
            bool valid = markers.Count <= 4096;
            foreach (float marker in markers)
                valid &= float.IsFinite(marker) && marker >= 0f;
            RequireParameter(valid, "marker positions", "at most 4096 finite, non-negative positions are supported");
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
