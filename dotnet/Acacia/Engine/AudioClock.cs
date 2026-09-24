namespace Acacia.Engine;

public enum Quantization : byte
{
    None = 0,
    NextBeat = 1,
    NextHalfBeat = 2,
    NextBar = 3,
    NextBeatMultiple = 4,
}

public static class AudioClock
{
    public static IDisposable OnBeat(Action<AudioBeatEvent> callback) => AudioEventDispatcher.OnBeat(callback);
    public static IDisposable OnBar(Action<AudioBarEvent> callback) => AudioEventDispatcher.OnBar(callback);
    public static IDisposable OnSubdivision(Action<AudioSubdivisionEvent> callback) => AudioEventDispatcher.OnSubdivision(callback);

    public static double BPM
    {
        get => ReadFinite(NativeMethods.acacia_audio_clock_get_bpm(), "Audio tempo read failed");
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            ArgumentOutOfRangeException.ThrowIfNegativeOrZero(value);
            AudioInterop.Check(NativeMethods.acacia_audio_clock_set_bpm(value), "Audio tempo change failed");
        }
    }

    public static (byte BeatsPerBar, byte BeatUnit) TimeSignature
    {
        get
        {
            ushort value = NativeMethods.acacia_audio_clock_get_signature();
            if (value == 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio time signature read failed"));
            return ((byte)(value & 255), (byte)(value >> 8));
        }
        set
        {
            ArgumentOutOfRangeException.ThrowIfZero(value.BeatsPerBar);
            ArgumentOutOfRangeException.ThrowIfZero(value.BeatUnit);
            AudioInterop.Check(NativeMethods.acacia_audio_clock_set_signature(value.BeatsPerBar, value.BeatUnit), "Audio time signature change failed");
        }
    }

    public static double CurrentBeat => ReadFinite(NativeMethods.acacia_audio_clock_get_beat(), "Audio beat read failed");

    public static uint CurrentBar
    {
        get
        {
            uint bar = NativeMethods.acacia_audio_clock_get_bar();
            if (bar == 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio bar read failed"));
            return bar;
        }
    }

    public static double QuantizeTo(Quantization quantization, byte beatMultiple = 1) => Resolve(quantization, beatMultiple).Seconds;

    internal static void Validate(Quantization quantization, byte beatMultiple)
    {
        if (!Enum.IsDefined(quantization))
            throw new ArgumentOutOfRangeException(nameof(quantization));
        if (quantization == Quantization.NextBeatMultiple)
            ArgumentOutOfRangeException.ThrowIfZero(beatMultiple);
    }

    internal static unsafe (ulong Sample, double Seconds) Resolve(Quantization quantization, byte beatMultiple)
    {
        Validate(quantization, beatMultiple);
        ulong sample;
        double seconds;
        AudioInterop.Check(NativeMethods.acacia_audio_clock_quantize((byte)quantization, beatMultiple, (IntPtr)(&sample), (IntPtr)(&seconds)), "Audio quantization failed");
        return (sample, seconds);
    }

    private static double ReadFinite(double value, string message)
    {
        if (!double.IsFinite(value))
            throw new InvalidOperationException(NativeErrors.Describe(message));
        return value;
    }
}
