using Acacia.Engine.Audio;

namespace Acacia.Engine;

/// <summary>A registered factory. Unregister prevents future use; existing effects
/// and voices retain their instances until reclamation completes.</summary>
internal readonly record struct AudioProcessor
{
    internal AudioProcessor(ulong id) => Id = id;

    public ulong Id { get; }

    public string Name
    {
        get
        {
            ulong id = Id;
            return AudioInterop.ReadText(0, (_, buffer, capacity) =>
                NativeMethods.acacia_audio_processor_get_name(id, buffer, capacity)
            );
        }
    }

    public unsafe AudioProcessorStatus Status
    {
        get
        {
            FfiAudioProcessorInfo info;
            AudioInterop.Check(
                NativeMethods.acacia_audio_processor_get_info(Id, (IntPtr)(&info)),
                "Audio processor status read failed"
            );
            if (info.Kind > 1)
                throw new InvalidOperationException("Unknown audio processor kind.");
            return new(
                (AudioProcessorKind)info.Kind,
                info.Faults,
                info.LiveInstances,
                checked((int)info.ParameterCount)
            );
        }
    }

    public unsafe AudioEffectParameterInfo GetParameterInfo(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        ulong id = Id;
        FfiAudioEffectParameterInfo info;
        AudioInterop.Check(
            NativeMethods.acacia_audio_processor_get_param_info(id, (uint)index, (IntPtr)(&info)),
            "Audio processor parameter read failed"
        );
        string name = AudioInterop.ReadText(0, (_, buffer, capacity) =>
            NativeMethods.acacia_audio_processor_get_param_name(id, (uint)index, buffer, capacity)
        );
        return AudioEffectParameterInfo.FromNative(name, in info, info.Shape == 3 ? DataDefault(index) : default);
    }

    private unsafe byte[] DataDefault(int index)
    {
        int count = NativeMethods.acacia_audio_processor_get_param_data_default(Id, (uint)index, IntPtr.Zero, 0);
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio processor data default read failed"));
        byte[] bytes = new byte[count];
        fixed (byte* buffer = bytes)
            if (
                NativeMethods.acacia_audio_processor_get_param_data_default(Id, (uint)index, (IntPtr)buffer, count)
                != count
            )
                throw new InvalidOperationException(
                    NativeErrors.Describe("Audio processor data default changed during read")
                );
        return bytes;
    }

    public void Unregister() =>
        AudioInterop.Check(NativeMethods.acacia_audio_processor_unregister(Id), "Audio processor unregister failed");
}
