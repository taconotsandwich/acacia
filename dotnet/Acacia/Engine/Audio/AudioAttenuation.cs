namespace Acacia.Engine.Audio;

/// <summary>How a sound fades with distance. Unset, it falls by the inverse square from 1 to 100 meters.</summary>
public readonly record struct AudioAttenuation
{
    private const float DefaultMinDistance = 1f;
    private const float DefaultMaxDistance = 100f;

    private readonly float? _minDistance;
    private readonly float? _maxDistance;
    private readonly AudioAttenuationMode? _model;

    /// <summary>Distance where attenuation begins. Defaults to 1.</summary>
    public float MinDistance
    {
        get => _minDistance ?? DefaultMinDistance;
        init => _minDistance = AudioUnset.Store(value, DefaultMinDistance);
    }

    /// <summary>Distance where attenuation reaches its minimum gain. Defaults to 100.</summary>
    public float MaxDistance
    {
        get => _maxDistance ?? DefaultMaxDistance;
        init => _maxDistance = AudioUnset.Store(value, DefaultMaxDistance);
    }

    /// <summary>Distance falloff model. Defaults to <see cref="AudioAttenuationMode.InverseSquared"/>.</summary>
    public AudioAttenuationMode Model
    {
        get => _model ?? AudioAttenuationMode.Default;
        init
        {
            ArgumentNullException.ThrowIfNull(value);
            _model = value is AudioAttenuationMode.InverseSquared ? null : value;
        }
    }

    internal static unsafe AudioAttenuationPoint[] ReadCurve(Entity entity, bool spatial3D)
    {
        int count = spatial3D
            ? NativeMethods.acacia_audio_source3d_get_attenuation_curve(entity, IntPtr.Zero, 0)
            : NativeMethods.acacia_audio_source2d_get_attenuation_curve(entity, IntPtr.Zero, 0);
        if (count < 0)
            throw AudioException.Failure("Audio attenuation read failed");
        FfiAudioAttenuationPoint[] points = new FfiAudioAttenuationPoint[count];
        fixed (FfiAudioAttenuationPoint* buffer = points)
        {
            int copied = spatial3D
                ? NativeMethods.acacia_audio_source3d_get_attenuation_curve(entity, (IntPtr)buffer, count)
                : NativeMethods.acacia_audio_source2d_get_attenuation_curve(entity, (IntPtr)buffer, count);
            if (copied < 0)
                throw AudioException.Failure("Audio attenuation read failed");
            if (copied != count)
                throw new InvalidOperationException("Audio attenuation changed while being read.");
        }
        return points.Select(point => new AudioAttenuationPoint(point.Distance, point.Gain)).ToArray();
    }

    /// <summary>The points of a custom model, copied, and none for a built-in one.</summary>
    internal FfiAudioAttenuationPoint[] CopyCurve() =>
        Model is AudioAttenuationMode.Custom { Curve: { } curve }
            ? curve
                .Select(point => new FfiAudioAttenuationPoint { Distance = point.Distance, Gain = point.Gain })
                .ToArray()
            : [];

    internal unsafe void WriteSource(Entity entity, bool spatial3D)
    {
        AudioGuards.RequireAttenuation(this, nameof(AudioAttenuation));
        FfiAudioAttenuationPoint[] points = CopyCurve();
        fixed (FfiAudioAttenuationPoint* buffer = points)
        {
            StatusCode status = spatial3D
                ? NativeMethods.acacia_audio_source3d_set_attenuation(
                    entity,
                    MinDistance,
                    MaxDistance,
                    Model.Code,
                    (IntPtr)buffer,
                    (uint)points.Length
                )
                : NativeMethods.acacia_audio_source2d_set_attenuation(
                    entity,
                    MinDistance,
                    MaxDistance,
                    Model.Code,
                    (IntPtr)buffer,
                    (uint)points.Length
                );
            AudioInterop.Check(status, "Audio attenuation write failed");
        }
    }
}
