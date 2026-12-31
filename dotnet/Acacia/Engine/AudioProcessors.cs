using Acacia.Engine.Audio;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal static class AudioProcessors
{
    /// <summary>The factory runs on the control thread and must return a fresh instance.
    /// Registrations live until explicit unregister or world shutdown; live instances
    /// keep callbacks rooted until native reclamation finishes.</summary>
    public static AudioProcessor RegisterEffect(
        string name,
        ReadOnlySpan<AudioEffectParameterInfo> parameters,
        Func<AudioProcessorFormat, IAudioEffectProcessor> factory
    )
    {
        ArgumentNullException.ThrowIfNull(factory);
        return Register(name, parameters, factory, true);
    }

    public static AudioProcessor RegisterSpatializer(string name, Func<AudioProcessorFormat, IAudioSpatializer> factory)
    {
        ArgumentNullException.ThrowIfNull(factory);
        return Register(name, [], factory, false);
    }

    private static unsafe AudioProcessor Register(
        string name,
        ReadOnlySpan<AudioEffectParameterInfo> parameters,
        Func<AudioProcessorFormat, IAudioProcessor> factory,
        bool dsp
    )
    {
        byte[] bytes = ProcessorName(name);
        using var table = new AudioProcessorParameters(parameters);
        var handle = RuntimeGCHandle.Alloc(factory);
        try
        {
            var common = AudioProcessorThunks.Descriptor(RuntimeGCHandle.ToIntPtr(handle), dsp);
            ulong id;
            StatusCode status;
            fixed (byte* text = bytes)
            {
                if (dsp)
                {
                    var descriptor = new FfiAudioEffectDescriptor
                    {
                        Processor = common,
                        Parameters = table.Pointer,
                        ParameterCount = table.Count,
                    };
                    status = NativeMethods.acacia_audio_processor_register_effect(
                        (IntPtr)text,
                        bytes.Length,
                        (IntPtr)(&descriptor),
                        (IntPtr)(&id)
                    );
                }
                else
                {
                    var descriptor = new FfiAudioSpatializerDescriptor
                    {
                        Processor = common,
                        SetDirection = AudioProcessorThunks.DirectionCallback,
                    };
                    status = NativeMethods.acacia_audio_processor_register_spatializer(
                        (IntPtr)text,
                        bytes.Length,
                        (IntPtr)(&descriptor),
                        (IntPtr)(&id)
                    );
                }
            }
            AudioInterop.Check(status, "Audio processor registration failed");
            // Success transfers this GCHandle to native release_context, even
            // if the returned id were invalid. Never release a retained callback.
            handle = default;
            if (id == 0)
                throw new BadImageFormatException("Audio registration returned an invalid processor id.");
            return new AudioProcessor(id);
        }
        finally
        {
            if (handle.IsAllocated)
                handle.Free();
        }
    }

    private static byte[] ProcessorName(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        AudioGuards.RequireParameter(
            !string.IsNullOrWhiteSpace(name) && bytes.Length <= 256 && !name.Contains('\0'),
            "native audio processor",
            "processor name must contain 1..256 bytes without NUL"
        );
        return bytes;
    }

    private static byte[] NameBytes(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        if (bytes.Length > 256 || name.Contains('\0'))
            throw new ArgumentException("Processor names must contain 1..256 UTF-8 bytes without NUL.", nameof(name));
        return bytes;
    }

    public static unsafe AudioProcessor? Find(string name)
    {
        byte[] bytes = NameBytes(name);
        ulong id;
        int result;
        fixed (byte* text = bytes)
            result = NativeMethods.acacia_audio_processor_find((IntPtr)text, bytes.Length, (IntPtr)(&id));
        return result switch
        {
            0 => null,
            1 => new AudioProcessor(id),
            _ => throw AudioException.Failure("Audio processor lookup failed"),
        };
    }

    public static unsafe AudioProcessor[] List()
    {
        int count = NativeMethods.acacia_audio_processor_get_count();
        if (count < 0)
            throw AudioException.Failure("Audio processor enumeration failed");
        var result = new AudioProcessor[count];
        for (int index = 0; index < count; index++)
        {
            FfiAudioProcessorInfo info;
            AudioInterop.Check(
                NativeMethods.acacia_audio_processor_get_at((uint)index, (IntPtr)(&info)),
                "Audio processor enumeration failed"
            );
            result[index] = new AudioProcessor(info.Id);
        }
        return result;
    }
}
