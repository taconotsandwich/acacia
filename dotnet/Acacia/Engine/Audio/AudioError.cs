#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>Why the engine refused an audio call. <see cref="AudioException.Error"/> carries it.</summary>
public abstract record AudioError
{
    private AudioError() { }

    /// <summary>The audio memory budget has no room for what the call needs.</summary>
    public sealed record MemoryBudget(AudioMemoryCategory? Category, long Requested, long Available) : AudioError;

    /// <summary>The audio data is in a format the engine does not read.</summary>
    public sealed record UnsupportedFormat(string Message) : AudioError;

    /// <summary>The audio data could not be decoded.</summary>
    public sealed record Decode(string Message) : AudioError;

    /// <summary>The position is past the end of the sound.</summary>
    public sealed record SeekOutOfRange(ulong Requested, ulong Total) : AudioError;

    /// <summary>Reading or writing a file or a device stream failed.</summary>
    public sealed record IO(string Message) : AudioError;

    /// <summary>Every voice is in use.</summary>
    public sealed record NoVoiceSlot : AudioError;

    /// <summary>The mixer has no such bus, or the bus cannot take the change.</summary>
    public sealed record InvalidBus(string Bus) : AudioError;

    /// <summary>The sample rate, channel count or length of the clip is not usable.</summary>
    public sealed record InvalidClipMetadata : AudioError;

    /// <summary>The clip has more channels than the engine renders.</summary>
    public sealed record TooManyChannels(int Channels, int MaxChannels) : AudioError;

    /// <summary>The sample rate of the clip is too far from the mixer rate.</summary>
    public sealed record SampleRateRatioExceeded(double Ratio, float MaxRatio) : AudioError;

    /// <summary>The queue of commands to the audio thread is full.</summary>
    public sealed record CommandQueueFull : AudioError;

    /// <summary>A value is outside what its parameter accepts.</summary>
    public sealed record InvalidParameter(string Name, string Reason) : AudioError;

    /// <summary>The event, its instance or a setting of it is not usable.</summary>
    public sealed record InvalidEvent(string Message) : AudioError;

    /// <summary>The source graph is not valid.</summary>
    public sealed record InvalidGraph(string Message) : AudioError;

    /// <summary>The audio device or its driver failed.</summary>
    public sealed record Device(string Message) : AudioError;

    /// <summary>The audio device went away.</summary>
    public sealed record DeviceLost(string Message) : AudioError;

    /// <summary>The app may not open the microphone.</summary>
    public sealed record InputPermission(AudioInputPermission Permission) : AudioError;

    /// <summary>The audio error the last failed native call left, or null when it failed with another.</summary>
    internal static unsafe AudioError? TakeNative()
    {
        byte code = NativeMethods.acacia_audio_last_error();
        if (code == byte.MaxValue)
            return null;
        FfiAudioErrorNumbers numbers = default;
        NativeMethods.acacia_audio_last_error_numbers((IntPtr)(&numbers));
        return code switch
        {
            0 => new MemoryBudget(
                numbers.Choice == byte.MaxValue ? null : (AudioMemoryCategory)numbers.Choice,
                (long)numbers.Requested,
                (long)numbers.Available
            ),
            1 => new UnsupportedFormat(Text(0)),
            2 => new Decode(Text(0)),
            3 => new SeekOutOfRange(numbers.Requested, numbers.Available),
            4 => new IO(Text(0)),
            5 => new NoVoiceSlot(),
            6 => new InvalidBus(Text(0)),
            7 => new InvalidClipMetadata(),
            8 => new TooManyChannels((int)numbers.Requested, (int)numbers.Available),
            9 => new SampleRateRatioExceeded(numbers.Ratio, numbers.MaxRatio),
            10 => new CommandQueueFull(),
            11 => new InvalidParameter(Text(0), Text(1)),
            12 => new InvalidEvent(Text(0)),
            13 => new InvalidGraph(Text(0)),
            14 => new Device(Text(0)),
            15 => new DeviceLost(Text(0)),
            16 => new InputPermission((AudioInputPermission)numbers.Choice),
            _ => null,
        };
    }

    private static unsafe string Text(byte part)
    {
        int length = NativeMethods.acacia_audio_last_error_text(part, IntPtr.Zero, 0);
        if (length <= 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* buffer = bytes)
            _ = NativeMethods.acacia_audio_last_error_text(part, (IntPtr)buffer, length);
        return System.Text.Encoding.UTF8.GetString(bytes);
    }
}
