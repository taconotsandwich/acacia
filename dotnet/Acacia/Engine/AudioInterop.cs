using System.Numerics;

namespace Acacia.Engine;

internal static unsafe class AudioInterop
{
    internal delegate int TextReader(uint id, IntPtr buffer, int capacity);

    internal static bool ReadBool(byte value, string operation) => value switch
    {
        0 => false,
        1 => true,
        _ => throw new InvalidOperationException(NativeErrors.Describe(operation)),
    };

    internal static void Check(StatusCode status, string operation)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(operation, status));
    }

    internal static string ReadText(uint id, TextReader reader)
    {
        int length = reader(id, IntPtr.Zero, 0);
        if (length < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio name read failed"));
        byte[] bytes = new byte[length];
        fixed (byte* buffer = bytes)
        {
            if (reader(id, (IntPtr)buffer, bytes.Length) != bytes.Length)
                throw new InvalidOperationException("Audio name changed while being read.");
        }
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    internal static string ReadEntityString(
        Entity entity,
        Func<Entity, IntPtr, int, IntPtr, StatusCode> reader,
        string operation)
    {
        int length;
        Check(reader(entity, IntPtr.Zero, 0, (IntPtr)(&length)), operation);
        if (length == 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* buffer = bytes)
            Check(reader(entity, (IntPtr)buffer, bytes.Length, (IntPtr)(&length)), operation);
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    internal static void WriteEntityString(
        Entity entity,
        string value,
        Func<Entity, IntPtr, int, StatusCode> writer,
        string operation)
    {
        ArgumentNullException.ThrowIfNull(value);
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(value);
        fixed (byte* buffer = bytes)
            Check(writer(entity, (IntPtr)buffer, bytes.Length), operation);
    }

    internal static string? ReadOptionalEntityString(
        Entity entity,
        Func<Entity, IntPtr, IntPtr, int, IntPtr, StatusCode> reader,
        string operation)
    {
        byte has;
        int length;
        Check(reader(entity, (IntPtr)(&has), IntPtr.Zero, 0, (IntPtr)(&length)), operation);
        if (has == 0)
            return null;
        if (length == 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* buffer = bytes)
            Check(reader(entity, (IntPtr)(&has), (IntPtr)buffer, bytes.Length, (IntPtr)(&length)), operation);
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    internal static void WriteOptionalEntityString(
        Entity entity,
        string? value,
        Func<Entity, byte, IntPtr, int, StatusCode> writer,
        string operation)
    {
        if (value is null)
        {
            Check(writer(entity, 0, IntPtr.Zero, 0), operation);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(value);
        fixed (byte* buffer = bytes)
            Check(writer(entity, 1, (IntPtr)buffer, bytes.Length), operation);
    }

    internal static float ReadEntityFloat(
        Entity entity,
        Func<Entity, IntPtr, StatusCode> reader,
        string operation)
    {
        float value;
        Check(reader(entity, (IntPtr)(&value)), operation);
        return value;
    }

    internal static void WriteEntityFloat(
        Entity entity,
        float value,
        Func<Entity, float, StatusCode> writer,
        string operation)
        => Check(writer(entity, value), operation);
}

internal sealed class AudioListenerVtable
{
    internal readonly Func<Entity, int> GetIndex;
    internal readonly Func<Entity, byte, StatusCode> SetIndex;
    internal readonly Func<Entity, float> GetWeight;
    internal readonly Func<Entity, float, StatusCode> SetWeight;
    internal readonly Func<Entity, float> GetVolume;
    internal readonly Func<Entity, float, StatusCode> SetVolume;
    internal readonly Func<Entity, IntPtr, StatusCode> GetZoneLayers;
    internal readonly Func<Entity, uint, StatusCode> SetZoneLayers;

    internal AudioListenerVtable(
        Func<Entity, int> getIndex,
        Func<Entity, byte, StatusCode> setIndex,
        Func<Entity, float> getWeight,
        Func<Entity, float, StatusCode> setWeight,
        Func<Entity, float> getVolume,
        Func<Entity, float, StatusCode> setVolume,
        Func<Entity, IntPtr, StatusCode> getZoneLayers,
        Func<Entity, uint, StatusCode> setZoneLayers)
    {
        GetIndex = getIndex;
        SetIndex = setIndex;
        GetWeight = getWeight;
        SetWeight = setWeight;
        GetVolume = getVolume;
        SetVolume = setVolume;
        GetZoneLayers = getZoneLayers;
        SetZoneLayers = setZoneLayers;
    }
}

internal sealed class AudioListenerCore(Entity entity, AudioListenerVtable vtable)
{
    internal int Index
    {
        get
        {
            int index = vtable.GetIndex(entity);
            if (index < 0 || index >= Audio.MaxListeners)
                throw new InvalidOperationException("Audio listener index read failed");
            return index;
        }
        set
        {
            Audio.RequireListenerIndex(value);
            AudioInterop.Check(vtable.SetIndex(entity, (byte)value), "Audio listener index change failed");
        }
    }

    internal float Weight
    {
        get
        {
            float weight = vtable.GetWeight(entity);
            if (!float.IsFinite(weight) || weight < 0)
                throw new InvalidOperationException("Audio listener weight read failed");
            return weight;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            AudioInterop.Check(vtable.SetWeight(entity, value), "Audio listener weight change failed");
        }
    }

    internal float Volume
    {
        get
        {
            float volume = vtable.GetVolume(entity);
            AudioGuards.RequireNonNegative(volume, nameof(Volume));
            return volume;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            AudioInterop.Check(vtable.SetVolume(entity, value), "Audio listener volume change failed");
        }
    }

    internal unsafe ZoneLayerMask ZoneLayers
    {
        get
        {
            uint layers;
            AudioInterop.Check(
                vtable.GetZoneLayers(entity, (IntPtr)(&layers)),
                "Audio listener zone layers read failed");
            return new ZoneLayerMask(layers);
        }
        set => AudioInterop.Check(
            vtable.SetZoneLayers(entity, value.Value),
            "Audio listener zone layers change failed");
    }
}

internal sealed class AudioSourceVtable
{
    internal delegate StatusCode PlayCall(
        Entity entity,
        ulong sound,
        nint options,
        nint spatializerName,
        uint spatializerLength,
        nint preset,
        nint markerPositions,
        uint markerCount,
        nint concurrency,
        nint mixMatrix,
        nint ambisonic,
        nint attenuationCurve,
        uint attenuationCurveCount,
        nint voiceId);

    internal readonly bool Is3D;
    internal readonly string TypeName;
    internal readonly string Label;
    internal readonly Func<Entity, byte> HasSound;
    internal readonly PlayCall Play;
    internal readonly Func<Entity, ulong, StatusCode> SetSound;
    internal readonly Func<Entity, StatusCode> ClearSound;
    internal readonly Func<Entity, uint, StatusCode> StopAll;
    internal readonly Func<Entity, StatusCode> PauseAll;
    internal readonly Func<Entity, StatusCode> ResumeAll;
    internal readonly Func<Entity, nint, StatusCode> Get;
    internal readonly Func<Entity, nint, StatusCode> Set;

    internal AudioSourceVtable(
        bool is3D,
        string typeName,
        string label,
        Func<Entity, byte> hasSound,
        PlayCall play,
        Func<Entity, ulong, StatusCode> setSound,
        Func<Entity, StatusCode> clearSound,
        Func<Entity, uint, StatusCode> stopAll,
        Func<Entity, StatusCode> pauseAll,
        Func<Entity, StatusCode> resumeAll,
        Func<Entity, nint, StatusCode> get,
        Func<Entity, nint, StatusCode> set)
    {
        Is3D = is3D;
        TypeName = typeName;
        Label = label;
        HasSound = hasSound;
        Play = play;
        SetSound = setSound;
        ClearSound = clearSound;
        StopAll = stopAll;
        PauseAll = pauseAll;
        ResumeAll = resumeAll;
        Get = get;
        Set = set;
    }
}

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
                nameof(options));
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
                    (nint)(&voiceId)),
                $"{vtable.Label} play failed");
            return new AudioVoice(voiceId);
        }
    }

    internal void SetSound(AudioAsset sound)
    {
        ArgumentNullException.ThrowIfNull(sound);
        if (sound.Id.IsEmpty)
            throw new InvalidOperationException("Audio asset has no stable ID.");
        if (sound.Handle == 0)
            throw new InvalidOperationException("Audio asset has no loaded handle.");

        AudioInterop.Check(vtable.SetSound(Entity, sound.Handle), $"{vtable.Label} sound assignment failed");
    }

    internal void ClearSound() =>
        AudioInterop.Check(vtable.ClearSound(Entity), $"{vtable.Label} sound clear failed");

    internal void StopAll(float fadeSeconds) =>
        AudioInterop.Check(
            vtable.StopAll(Entity, AudioVoice.SecondsToMilliseconds(fadeSeconds)),
            $"{vtable.Label} stop failed");

    internal void PauseAll() =>
        AudioInterop.Check(vtable.PauseAll(Entity), $"{vtable.Label} pause failed");

    internal void ResumeAll() =>
        AudioInterop.Check(vtable.ResumeAll(Entity), $"{vtable.Label} resume failed");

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

    internal bool Loop
    {
        get => ReadData().LoopEnabled != 0;
        set
        {
            FfiAudioSource data = ReadData();
            data.LoopEnabled = value ? (byte)1 : (byte)0;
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
        return data.ConeEnabled == 0 ? null : new AudioCone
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
