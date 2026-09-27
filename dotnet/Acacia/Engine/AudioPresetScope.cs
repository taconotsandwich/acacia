using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine;

internal sealed unsafe class AudioPresetScope : IDisposable
{
    private readonly List<IntPtr> allocations = new();
    internal IntPtr Pointer { get; private set; }

    internal AudioPresetScope(AudioVoicePreset? preset)
    {
        if (preset is null)
            return;
        try
        {
            ArgumentNullException.ThrowIfNull(preset.Effects);
            ArgumentNullException.ThrowIfNull(preset.Sends);
            ArgumentNullException.ThrowIfNull(preset.VolumeModulators);
            AudioEffectPreset[] effects = preset.Effects.ToArray();
            AudioVoiceSend[] sends = preset.Sends.ToArray();
            AudioVolumeModulator[] modulators = preset.VolumeModulators.ToArray();
            if (effects.Length > 8 || sends.Length > 8 || modulators.Length > 8)
                throw new ArgumentException("A voice preset supports at most eight effects, eight sends and eight volume modulators.", nameof(preset));

            FfiAudioEffectPreset* effectBuffer = Allocate<FfiAudioEffectPreset>(effects.Length);
            for (int slot = 0; slot < effects.Length; slot++)
                effectBuffer[slot] = ConvertEffect(effects[slot]);

            FfiAudioVoiceSend* sendBuffer = Allocate<FfiAudioVoiceSend>(sends.Length);
            for (int slot = 0; slot < sends.Length; slot++)
            {
                AudioGuards.RequireNonNegative(sends[slot].Level, nameof(preset));
                sendBuffer[slot] = new FfiAudioVoiceSend
                {
                    Bus = sends[slot].Bus.Value,
                    Level = sends[slot].Level,
                    PreFader = sends[slot].PreFader ? (byte)1 : (byte)0,
                };
            }
            FfiAudioVoicePreset* value = Allocate<FfiAudioVoicePreset>(1);
            FfiAudioVolumeModulator* modulatorBuffer = Allocate<FfiAudioVolumeModulator>(modulators.Length);
            for (int slot = 0; slot < modulators.Length; slot++)
            {
                ArgumentNullException.ThrowIfNull(modulators[slot]);
                modulatorBuffer[slot] = modulators[slot].ToNative();
            }
            *value = new FfiAudioVoicePreset
            {
                Effects = (IntPtr)effectBuffer,
                Sends = (IntPtr)sendBuffer,
                EffectCount = (uint)effects.Length,
                SendCount = (uint)sends.Length,
                VolumeModulators = (IntPtr)modulatorBuffer,
                ModulatorCount = (uint)modulators.Length,
            };
            Pointer = (IntPtr)value;
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    private FfiAudioEffectPreset ConvertEffect(AudioEffectPreset effect)
    {
        if (!Enum.IsDefined(effect.Type) || effect.Type == AudioEffectType.Custom)
            throw new ArgumentOutOfRangeException(nameof(effect), "Presets require a built-in effect type.");
        AudioEffectParameter[] parameters = effect.Parameters?.ToArray() ?? Array.Empty<AudioEffectParameter>();
        if (parameters.Length > 64)
            throw new ArgumentException("A preset effect supports at most 64 parameter edits.", nameof(effect));
        FfiAudioEffectParameter* parameterBuffer = Allocate<FfiAudioEffectParameter>(parameters.Length);
        for (int index = 0; index < parameters.Length; index++)
        {
            ArgumentOutOfRangeException.ThrowIfNegative(parameters[index].Index);
            RuntimeReferenceGuards.RequireFinite(parameters[index].Value, nameof(effect));
            parameterBuffer[index] = new FfiAudioEffectParameter { Index = (uint)parameters[index].Index, Value = parameters[index].Value };
        }
        byte[] bytes = effect.ImpulseResponse is { } key ? Encoding.UTF8.GetBytes(key) : Array.Empty<byte>();
        if (bytes.Length > 4096 || (bytes.Length > 0 && effect.Type != AudioEffectType.ConvolutionReverb))
            throw new ArgumentException("Only convolution presets accept an impulse key, up to 4096 UTF-8 bytes.", nameof(effect));
        byte* impulse = Allocate<byte>(bytes.Length);
        bytes.CopyTo(new Span<byte>(impulse, bytes.Length));
        return new FfiAudioEffectPreset
        {
            Kind = (byte)effect.Type,
            Bypass = effect.Bypass ? (byte)1 : (byte)0,
            Parameters = (IntPtr)parameterBuffer,
            ParameterCount = (uint)parameters.Length,
            Impulse = (IntPtr)impulse,
            ImpulseLength = (uint)bytes.Length,
        };
    }

    private T* Allocate<T>(int count) where T : unmanaged
    {
        if (count == 0)
            return null;
        T* pointer = (T*)NativeMemory.AllocZeroed(checked((nuint)count * (nuint)sizeof(T)));
        if (pointer == null)
            throw new OutOfMemoryException();
        try { allocations.Add((IntPtr)pointer); }
        catch { NativeMemory.Free(pointer); throw; }
        return pointer;
    }

    public void Dispose()
    {
        foreach (IntPtr allocation in allocations)
            NativeMemory.Free((void*)allocation);
        allocations.Clear();
        Pointer = IntPtr.Zero;
    }
}
