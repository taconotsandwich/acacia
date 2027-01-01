namespace Acacia.Engine.Audio;

public sealed class AudioChannelMixMatrix
{
    private readonly float[] _gains;
    public int InputChannels { get; }
    public int OutputChannels { get; }
    public ReadOnlySpan<float> Gains => _gains;

    public AudioChannelMixMatrix(int inputChannels, int outputChannels, ReadOnlySpan<float> gains)
    {
        bool valid =
            inputChannels >= 1
            && inputChannels <= AudioSpeakerLayout.MaxChannels
            && outputChannels >= 1
            && outputChannels <= AudioSpeakerLayout.MaxChannels
            && gains.Length == inputChannels * outputChannels;
        foreach (float gain in gains)
            valid &= float.IsFinite(gain);
        AudioGuards.RequireParameter(
            valid,
            "channel layout",
            "matrix requires 1..=64 input/output channels and exactly one finite gain per connection"
        );
        InputChannels = inputChannels;
        OutputChannels = outputChannels;
        _gains = gains.ToArray();
    }

    /// <summary>The gain from an input channel to an output channel, or null when either is out of range.</summary>
    public float? GetGain(int output, int input) => Contains(output, input) ? _gains[Index(output, input)] : null;

    public void SetGain(int output, int input, float gain)
    {
        AudioGuards.RequireParameter(
            Contains(output, input) && float.IsFinite(gain),
            "channel layout",
            "matrix channel index must be in range and gain must be finite"
        );
        _gains[Index(output, input)] = gain;
    }

    private bool Contains(int output, int input) =>
        output >= 0 && output < OutputChannels && input >= 0 && input < InputChannels;

    private int Index(int output, int input) => output * InputChannels + input;

    public static unsafe AudioChannelMixMatrix ForLayouts(AudioSpeakerLayout input, AudioSpeakerLayout output)
    {
        ArgumentNullException.ThrowIfNull(input);
        ArgumentNullException.ThrowIfNull(output);
        FfiAudioSpeakerLayout source = input.ToNative(),
            destination = output.ToNative();
        float[] gains = new float[input.Channels * output.Channels];
        fixed (float* pointer = gains)
            AudioInterop.Check(
                NativeMethods.acacia_audio_mix_matrix_default(
                    (IntPtr)(&source),
                    (IntPtr)(&destination),
                    (IntPtr)pointer,
                    (uint)gains.Length
                ),
                "Default channel matrix failed"
            );
        return new(input.Channels, output.Channels, gains);
    }

    public unsafe void Process(ReadOnlySpan<float> input, Span<float> output)
    {
        AudioGuards.RequireParameter(
            input.Length % InputChannels == 0
                && output.Length % OutputChannels == 0
                && input.Length / InputChannels == output.Length / OutputChannels,
            "channel layout",
            "matrix input and output must contain the same number of complete frames"
        );
        if (input.Overlaps(output) || Gains.Overlaps(output))
            throw new ArgumentException("Output must not overlap input or matrix gains.", nameof(output));
        fixed (float* gainsPointer = _gains)
        fixed (float* inputPointer = input)
        fixed (float* outputPointer = output)
        {
            FfiAudioMixMatrix matrix = new()
            {
                InputChannels = (ushort)InputChannels,
                OutputChannels = (ushort)OutputChannels,
                Gains = (IntPtr)gainsPointer,
                GainCount = (uint)_gains.Length,
            };
            AudioInterop.Check(
                NativeMethods.acacia_audio_mix_matrix_process(
                    (IntPtr)(&matrix),
                    (IntPtr)inputPointer,
                    (uint)input.Length,
                    (IntPtr)outputPointer,
                    (uint)output.Length
                ),
                "Channel matrix conversion failed"
            );
        }
    }
}
