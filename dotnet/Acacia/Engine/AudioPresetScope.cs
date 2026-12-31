using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed unsafe class AudioPresetScope : IDisposable
{
    private readonly List<IntPtr> _allocations = new();
    internal IntPtr Pointer { get; private set; }

    internal AudioPresetScope(AudioPreset? preset, bool bus = false)
    {
        if (preset is null)
            return;
        try
        {
            ArgumentNullException.ThrowIfNull(preset.Effects);
            ArgumentNullException.ThrowIfNull(preset.Sends);
            ArgumentNullException.ThrowIfNull(preset.Modulators);
            RequireCounts(preset.Effects.Count, preset.Sends.Count, preset.Modulators.Count);
            AudioEffectPreset[] effects = preset.Effects.ToArray();
            AudioVoiceSend[] sends = preset.Sends.ToArray();
            AudioModulator?[] modulators = preset.Modulators.ToArray();
            RequireCounts(effects.Length, sends.Length, modulators.Length);

            FfiAudioModulator* modulatorBuffer = Allocate<FfiAudioModulator>(modulators.Length);
            for (int slot = 0; slot < modulators.Length; slot++)
            {
                modulatorBuffer[slot] = modulators[slot]?.ToNative() ?? default;
            }

            FfiAudioVoiceSend* sendBuffer = Allocate<FfiAudioVoiceSend>(sends.Length);
            for (int slot = 0; slot < sends.Length; slot++)
            {
                RequireSendLevel(sends[slot].Level, bus);
                sendBuffer[slot] = new FfiAudioVoiceSend
                {
                    Bus = sends[slot].Bus.Value,
                    Level = sends[slot].Level,
                    PreFader = sends[slot].Tap == AudioSendTap.PreFader ? (byte)1 : (byte)0,
                };
            }

            FfiAudioEffectPreset* effectBuffer = Allocate<FfiAudioEffectPreset>(effects.Length);
            for (int slot = 0; slot < effects.Length; slot++)
                effectBuffer[slot] = ConvertEffect(effects[slot]);
            FfiAudioPreset* value = Allocate<FfiAudioPreset>(1);
            *value = new FfiAudioPreset
            {
                Effects = (IntPtr)effectBuffer,
                Sends = (IntPtr)sendBuffer,
                EffectCount = (uint)effects.Length,
                SendCount = (uint)sends.Length,
                Modulators = (IntPtr)modulatorBuffer,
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
        effect.Validate();
        AudioEffectParameter[] parameters = effect.Parameters?.ToArray() ?? Array.Empty<AudioEffectParameter>();
        effect = effect with { Parameters = parameters };
        effect.Validate();
        AudioGuards.RequireParameter(
            parameters.Length <= 64,
            "effect preset",
            "at most 64 parameter edits are supported"
        );
        FfiAudioEffectParameter* parameterBuffer = Allocate<FfiAudioEffectParameter>(parameters.Length);
        for (int index = 0; index < parameters.Length; index++)
        {
            ArgumentOutOfRangeException.ThrowIfNegative(parameters[index].Index);
            parameterBuffer[index] = new FfiAudioEffectParameter
            {
                Index = (uint)parameters[index].Index,
                Value = ConvertValue(parameters[index].Value),
            };
        }
        byte[] bytes = effect.ImpulseResponse is { } key ? Encoding.UTF8.GetBytes(key) : Array.Empty<byte>();
        if (bytes.Length > 4096 || (bytes.Length > 0 && effect.Kind != AudioEffectKind.ConvolutionReverb))
            throw new ArgumentException(
                "Only convolution presets accept an impulse key, up to 4096 UTF-8 bytes.",
                nameof(effect)
            );
        byte* impulse = Allocate<byte>(bytes.Length);
        bytes.CopyTo(new Span<byte>(impulse, bytes.Length));
        byte[] name = effect.Processor is { } processor ? Encoding.UTF8.GetBytes(processor) : Array.Empty<byte>();
        byte* nameBuffer = Allocate<byte>(name.Length);
        name.CopyTo(new Span<byte>(nameBuffer, name.Length));
        return new FfiAudioEffectPreset
        {
            Processor = (IntPtr)nameBuffer,
            ProcessorLength = (uint)name.Length,
            Kind = (byte)effect.Kind,
            Bypass = effect.Bypass ? (byte)1 : (byte)0,
            HasSidechain = effect.Sidechain.HasValue ? (byte)1 : (byte)0,
            Sidechain = effect.Sidechain?.Value ?? 0,
            Parameters = (IntPtr)parameterBuffer,
            ParameterCount = (uint)parameters.Length,
            Impulse = (IntPtr)impulse,
            ImpulseLength = (uint)bytes.Length,
        };
    }

    private FfiAudioEffectParameterValueView ConvertValue(AudioEffectParameterValue value)
    {
        switch (value)
        {
            case AudioEffectParameterValue.Float number:
                return new FfiAudioEffectParameterValueView { Kind = 0, FloatValue = number.Value };
            case AudioEffectParameterValue.Integer integer:
                return new FfiAudioEffectParameterValueView { Kind = 1, IntValue = integer.Value };
            case AudioEffectParameterValue.Boolean boolean:
                return new FfiAudioEffectParameterValueView { Kind = 2, BoolValue = boolean.Value ? (byte)1 : (byte)0 };
            case AudioEffectParameterValue.Data data:
                byte* bytes = Allocate<byte>(data.Value.Length);
                data.Value.Span.CopyTo(new Span<byte>(bytes, data.Value.Length));
                return new FfiAudioEffectParameterValueView
                {
                    Kind = 3,
                    Data = (IntPtr)bytes,
                    DataLen = (uint)data.Value.Length,
                };
            default:
                throw new ArgumentException("Unknown audio effect parameter value type.", nameof(value));
        }
    }

    private static void RequireCounts(int effects, int sends, int modulators) =>
        AudioGuards.RequireParameter(
            effects <= 8 && sends <= 8 && modulators <= 8,
            "audio preset",
            "at most eight effects, eight sends and eight modulators are supported"
        );

    private static void RequireSendLevel(float level, bool bus)
    {
        bool valid = float.IsFinite(level) && level >= 0;
        if (bus)
            AudioGuards.RequireParameter(valid, "bus preset", "invalid send, routing cycle or capacity exhausted");
        else
            AudioGuards.RequireParameter(valid, "send level", "must be finite and non-negative");
    }

    private T* Allocate<T>(int count)
        where T : unmanaged
    {
        if (count == 0)
            return null;
        T* pointer = (T*)NativeMemory.AllocZeroed(checked((nuint)count * (nuint)sizeof(T)));
        if (pointer == null)
            throw new OutOfMemoryException();
        try
        {
            _allocations.Add((IntPtr)pointer);
        }
        catch
        {
            NativeMemory.Free(pointer);
            throw;
        }
        return pointer;
    }

    public void Dispose()
    {
        foreach (IntPtr allocation in _allocations)
            NativeMemory.Free((void*)allocation);
        _allocations.Clear();
        Pointer = IntPtr.Zero;
    }
}
