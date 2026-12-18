using System.Numerics;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed class AudioSourceCore(EntityRef entityRef, AudioSourceVtable vtable)
{
    private Entity Entity => entityRef.Inner;

    internal bool HasSound => AudioGuards.ReadBoolByte(vtable.HasSound(Entity), nameof(HasSound));

    internal AudioBusId Bus
    {
        get => new(ReadData().BusId);
        set
        {
            FfiAudioSource data = ReadData();
            data.BusId = value.Value;
            WriteData(in data);
        }
    }

    internal AudioVoice Play(in AudioPlayOptions options)
    {
        AudioGuards.RequirePlayOptions(options, nameof(options));
        if (options.Placement.HasValue)
            throw new ArgumentException(
                "Audio source owns voice placement; omit Placement from play options.",
                nameof(options)
            );
        unsafe
        {
            using var scope = new AudioPlayScope(options);
            FfiAudioPlayOptions ffiOptions = scope.Value;
            uint voiceId;
            AudioInterop.Check(
                vtable.Play(
                    Entity,
                    0,
                    (nint)(&ffiOptions),
                    scope.SpatializerName,
                    scope.SpatializerLength,
                    scope.Preset,
                    scope.MarkerPositions,
                    scope.MarkerCount,
                    scope.Concurrency,
                    scope.MixMatrix,
                    scope.Ambisonic,
                    scope.AttenuationCurve,
                    scope.AttenuationCurveCount,
                    (nint)(&voiceId)
                ),
                $"{vtable.Label} play failed"
            );
            return new AudioVoice(voiceId);
        }
    }

    internal void SetSound(AudioClipAsset sound)
    {
        ArgumentNullException.ThrowIfNull(sound);
        if (sound.Id.IsEmpty)
            throw new InvalidOperationException("Audio asset has no stable ID.");
        if (sound.Handle == 0)
            throw new InvalidOperationException("Audio asset has no loaded handle.");

        AudioInterop.Check(vtable.SetSound(Entity, sound.Handle), $"{vtable.Label} sound assignment failed");
    }

    internal void ClearSound() => AudioInterop.Check(vtable.ClearSound(Entity), $"{vtable.Label} sound clear failed");

    internal void StopAll(float fadeSeconds) =>
        AudioInterop.Check(
            vtable.StopAll(Entity, AudioVoice.SecondsToMilliseconds(fadeSeconds)),
            $"{vtable.Label} stop failed"
        );

    internal void PauseAll() => AudioInterop.Check(vtable.PauseAll(Entity), $"{vtable.Label} pause failed");

    internal void ResumeAll() => AudioInterop.Check(vtable.ResumeAll(Entity), $"{vtable.Label} resume failed");

    internal bool IsPlaying => ReadData().IsPlaying != 0;

    internal AudioListenerSelection Listeners
    {
        get
        {
            FfiAudioSource data = ReadData();
            return new(data.ListenerMask, (AudioListenerBlend)data.ListenerBlend);
        }
        set
        {
            value.Validate();
            FfiAudioSource data = ReadData();
            data.ListenerMask = value.Mask;
            data.ListenerBlend = (byte)value.Blend;
            WriteData(in data);
        }
    }

    internal float Volume
    {
        get => ReadData().Volume;
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Volume = value;
            WriteData(in data);
        }
    }

    internal float PlaybackRate
    {
        get => ReadData().PlaybackRate;
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.PlaybackRate = value;
            WriteData(in data);
        }
    }

    internal AudioTimeStretchOptions TimeStretch
    {
        get
        {
            FfiAudioSource data = ReadData();
            return new(data.Tempo, data.TransposeSemitones, (AudioTimeStretchQuality)data.TimeStretchQuality);
        }
        set
        {
            value.Validate();
            FfiAudioSource data = ReadData();
            data.Tempo = value.Tempo;
            data.TransposeSemitones = value.TransposeSemitones;
            data.TimeStretchQuality = (byte)value.Quality;
            WriteData(in data);
        }
    }

    internal float Pan
    {
        get => ReadData().Pan;
        set
        {
            AudioGuards.RequirePan(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Pan = value;
            WriteData(in data);
        }
    }

    internal bool Looping
    {
        get => ReadData().Looping != 0;
        set
        {
            FfiAudioSource data = ReadData();
            data.Looping = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    internal AudioAttenuation Attenuation
    {
        get
        {
            FfiAudioSource data = ReadData();
            return new AudioAttenuation
            {
                MinDistance = data.MinDistance,
                MaxDistance = data.MaxDistance,
                Mode = (AudioAttenuationMode)data.FalloffModel,
                Curve = data.FalloffModel == 4 ? AudioAttenuation.ReadCurve(entityRef, vtable.Is3D) : null,
            };
        }
        set => value.WriteSource(entityRef, vtable.Is3D);
    }

    internal AudioCone? GetCone(Vector3 forward)
    {
        FfiAudioSource data = ReadData();
        return data.ConeEnabled == 0
            ? null
            : new AudioCone
            {
                InnerAngle = data.ConeInnerAngle,
                OuterAngle = data.ConeOuterAngle,
                OuterGain = data.ConeOuterGain,
                Forward = forward,
            };
    }

    internal void SetCone(AudioCone? value)
    {
        value?.Validate();
        FfiAudioSource data = ReadData();
        AudioCone cone = value ?? AudioCone.Omnidirectional;
        data.ConeEnabled = value.HasValue ? (byte)1 : (byte)0;
        data.ConeInnerAngle = cone.InnerAngle;
        data.ConeOuterAngle = cone.OuterAngle;
        data.ConeOuterGain = cone.OuterGain;
        WriteData(in data);
    }

    internal float Occlusion
    {
        get => ReadData().Occlusion;
        set
        {
            AudioGuards.RequireMasterVolume(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Occlusion = value;
            WriteData(in data);
        }
    }

    internal float Obstruction
    {
        get => ReadData().Obstruction;
        set
        {
            AudioGuards.RequireMasterVolume(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Obstruction = value;
            WriteData(in data);
        }
    }

    private unsafe FfiAudioSource ReadData()
    {
        FfiAudioSource data;
        AudioInterop.Check(vtable.Get(Entity, (nint)(&data)), $"{vtable.Label} read failed");
        AudioGuards.RequireSourceData(data, vtable.TypeName);
        return data;
    }

    private unsafe void WriteData(in FfiAudioSource data)
    {
        AudioGuards.RequireSourceData(data, vtable.TypeName);
        FfiAudioSource mutable = data;
        AudioInterop.Check(vtable.Set(Entity, (nint)(&mutable)), $"{vtable.Label} write failed");
    }
}
