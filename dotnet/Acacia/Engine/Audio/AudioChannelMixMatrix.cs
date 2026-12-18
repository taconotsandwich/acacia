namespace Acacia.Engine.Audio;

public sealed class AudioChannelMixMatrix
{
    private readonly float[] _gains;
    public int InputChannels { get; }
    public int OutputChannels { get; }
    public ReadOnlySpan<float> Gains => _gains;

    public AudioChannelMixMatrix(int inputChannels, int outputChannels, ReadOnlySpan<float> gains)
    {
        AudioSpeakerLayout.RequireChannels(inputChannels);
        AudioSpeakerLayout.RequireChannels(outputChannels);
        if (gains.Length != inputChannels * outputChannels)
            throw new ArgumentException("Matrix requires one gain per input/output connection.", nameof(gains));
        foreach (float gain in gains)
            RuntimeReferenceGuards.RequireFinite(gain, nameof(gains));
        InputChannels = inputChannels;
        OutputChannels = outputChannels;
        _gains = gains.ToArray();
    }

    public float this[int output, int input]
    {
        get => _gains[Index(output, input)];
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            _gains[Index(output, input)] = value;
        }
    }

    private int Index(int output, int input)
    {
        if (output < 0 || output >= OutputChannels)
            throw new ArgumentOutOfRangeException(nameof(output));
        if (input < 0 || input >= InputChannels)
            throw new ArgumentOutOfRangeException(nameof(input));
        return output * InputChannels + input;
    }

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
        if (
            input.Length % InputChannels != 0
            || output.Length % OutputChannels != 0
            || input.Length / InputChannels != output.Length / OutputChannels
        )
            throw new ArgumentException("Input and output must contain the same number of complete frames.");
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
