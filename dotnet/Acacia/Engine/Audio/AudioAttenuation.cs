namespace Acacia.Engine.Audio;

public readonly record struct AudioAttenuation
{
    /// <summary>Distance where attenuation begins.</summary>
    public float MinDistance { get; init; }

    /// <summary>Distance where attenuation reaches its minimum gain.</summary>
    public float MaxDistance { get; init; }

    /// <summary>Distance falloff model.</summary>
    public AudioAttenuationMode Mode { get; init; }
    public IReadOnlyList<AudioAttenuationPoint>? Curve { get; init; }

    internal static unsafe AudioAttenuationPoint[] ReadCurve(EntityRef entity, bool spatial3D)
    {
        int count = spatial3D
            ? NativeMethods.acacia_audio_source3d_get_attenuation_curve(entity.Inner, IntPtr.Zero, 0)
            : NativeMethods.acacia_audio_source2d_get_attenuation_curve(entity.Inner, IntPtr.Zero, 0);
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio attenuation read failed"));
        FfiAudioAttenuationPoint[] points = new FfiAudioAttenuationPoint[count];
        fixed (FfiAudioAttenuationPoint* buffer = points)
        {
            int copied = spatial3D
                ? NativeMethods.acacia_audio_source3d_get_attenuation_curve(entity.Inner, (IntPtr)buffer, count)
                : NativeMethods.acacia_audio_source2d_get_attenuation_curve(entity.Inner, (IntPtr)buffer, count);
            if (copied < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio attenuation read failed"));
            if (copied != count)
                throw new InvalidOperationException("Audio attenuation changed while being read.");
        }
        return points.Select(point => new AudioAttenuationPoint(point.Distance, point.Gain)).ToArray();
    }

    internal unsafe void WriteSource(EntityRef entity, bool spatial3D)
    {
        AudioGuards.RequireAttenuation(this, nameof(AudioAttenuation));
        var snapshot = this with { Curve = Curve?.ToArray() };
        AudioGuards.RequireAttenuation(snapshot, nameof(AudioAttenuation));
        FfiAudioAttenuationPoint[] points = snapshot
            .Curve?.Select(point => new FfiAudioAttenuationPoint { Distance = point.Distance, Gain = point.Gain })
            .ToArray()
            ?? [];
        fixed (FfiAudioAttenuationPoint* buffer = points)
        {
            StatusCode status = spatial3D
                ? NativeMethods.acacia_audio_source3d_set_attenuation(
                    entity.Inner,
                    MinDistance,
                    MaxDistance,
                    (byte)Mode,
                    (IntPtr)buffer,
                    (uint)points.Length
                )
                : NativeMethods.acacia_audio_source2d_set_attenuation(
                    entity.Inner,
                    MinDistance,
                    MaxDistance,
                    (byte)Mode,
                    (IntPtr)buffer,
                    (uint)points.Length
                );
            AudioInterop.Check(status, "Audio attenuation write failed");
        }
    }

    public static AudioAttenuation Default =>
        new()
        {
            MinDistance = 1f,
            MaxDistance = 100f,
            Mode = AudioAttenuationMode.InverseSquared,
        };
}
