using System.Runtime.InteropServices;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiAudioPlayOptions
{
    public uint Flags;
    public uint BusId;
    public float Volume;
    public float PlaybackRate;
    public float Pan;
    public float StartTime;
    public byte Looping;
    public byte Priority;
    public byte AttenuationMode;
    public byte FadeInShape;
    public float FadeInSeconds;
    public float AttenuationMinDistance;
    public float AttenuationMaxDistance;
    public float ConeInnerAngle;
    public float ConeOuterAngle;
    public float ConeOuterGain;
    public float ConeForwardX;
    public float ConeForwardY;
    public float ConeForwardZ;
    public float Occlusion;
    public float Obstruction;
    public ulong StartSample;
    public ulong LoopStart;
    public ulong LoopEnd;
    public float Tempo;
    public float TransposeSemitones;
    public byte TimeStretchQuality;
    public byte ListenerMask;
    public byte ListenerBlend;
    public FfiAudioPlacement Placement;

    public static FfiAudioPlayOptions From(in AudioPlayOptions options)
    {
        AudioGuards.RequirePlayOptions(options, nameof(options));

        var ffi = new FfiAudioPlayOptions();
        var flags = FfiAudioPlayOptionFlags.None;
        if (options.Listeners is { } listeners)
        {
            flags |= FfiAudioPlayOptionFlags.Listeners;
            ffi.ListenerMask = listeners.Mask;
            ffi.ListenerBlend = (byte)listeners.Blend;
        }
        if (options.TimeStretch is { } timeStretch)
        {
            flags |= FfiAudioPlayOptionFlags.TimeStretch;
            ffi.Tempo = timeStretch.Tempo;
            ffi.TransposeSemitones = timeStretch.TransposeSemitones;
            ffi.TimeStretchQuality = (byte)timeStretch.Quality;
        }
        if (options.UseClipMarkers == false)
            flags |= FfiAudioPlayOptionFlags.IgnoreClipMarkers;
        if (options.LoopRegion is { } loopRegion)
        {
            flags |= FfiAudioPlayOptionFlags.LoopRegion;
            ffi.LoopStart = loopRegion.Start;
            ffi.LoopEnd = loopRegion.End;
        }
        if (options.Spatializer is not null)
            flags |= FfiAudioPlayOptionFlags.Spatializer;

        if (options.Bus is { } bus)
        {
            flags |= FfiAudioPlayOptionFlags.Bus;
            ffi.BusId = bus.Value;
        }

        if (options.Volume is { } volume)
        {
            flags |= FfiAudioPlayOptionFlags.Volume;
            ffi.Volume = volume;
        }

        if (options.PlaybackRate is { } playbackRate)
        {
            flags |= FfiAudioPlayOptionFlags.PlaybackRate;
            ffi.PlaybackRate = playbackRate;
        }

        if (options.Pan is { } pan)
        {
            flags |= FfiAudioPlayOptionFlags.Pan;
            ffi.Pan = pan;
        }

        if (options.StartTime is { } startTime)
        {
            flags |= FfiAudioPlayOptionFlags.StartTime;
            ffi.StartTime = startTime;
        }

        if (options.Looping is { } looping)
        {
            flags |= FfiAudioPlayOptionFlags.Looping;
            ffi.Looping = looping ? (byte)1 : (byte)0;
        }

        if (options.Priority is { } priority)
        {
            flags |= FfiAudioPlayOptionFlags.Priority;
            ffi.Priority = priority.Value;
        }

        if (options.FadeIn is { } fadeIn)
        {
            flags |= FfiAudioPlayOptionFlags.FadeIn;
            ffi.FadeInSeconds = fadeIn.Seconds;
            ffi.FadeInShape = (byte)fadeIn.Shape;
        }

        if (options.Attenuation is { } attenuation)
        {
            attenuation = AudioGuards.RequireAttenuation(attenuation, nameof(options));
            flags |= FfiAudioPlayOptionFlags.Attenuation;
            ffi.AttenuationMinDistance = attenuation.MinDistance;
            ffi.AttenuationMaxDistance = attenuation.MaxDistance;
            ffi.AttenuationMode = (byte)attenuation.Mode;
        }

        if (options.Cone is { } cone)
        {
            flags |= FfiAudioPlayOptionFlags.Cone;
            ffi.ConeInnerAngle = cone.InnerAngle;
            ffi.ConeOuterAngle = cone.OuterAngle;
            ffi.ConeOuterGain = cone.OuterGain;
            ffi.ConeForwardX = cone.Forward.X;
            ffi.ConeForwardY = cone.Forward.Y;
            ffi.ConeForwardZ = cone.Forward.Z;
        }
        if (options.Occlusion is { } occlusion)
        {
            flags |= FfiAudioPlayOptionFlags.Occlusion;
            ffi.Occlusion = occlusion.Occlusion;
            ffi.Obstruction = occlusion.Obstruction;
        }
        if (options.Placement is { } placement)
        {
            AudioGuards.RequirePlacement(placement, nameof(options));
            flags |= FfiAudioPlayOptionFlags.Placement;
            ffi.Placement = placement.ToFfi();
        }
        AudioScheduledTime? at = options.StartAt;
        if (options.Quantize is { } grid && grid != Quantization.Immediate)
            throw new InvalidOperationException("Quantized playback requires an AudioPlayScope to own its schedule.");
        if (at is { } time)
        {
            var (kind, value) = time.Native;
            flags |= FfiAudioPlayOptionFlags.StartSample;
            if (kind == 1)
                flags |= FfiAudioPlayOptionFlags.MusicalStart;
            ffi.StartSample = value;
        }
        ffi.Flags = (uint)flags;
        return ffi;
    }
}
