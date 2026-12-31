namespace Acacia.Engine.Audio;

/// <summary>Why the engine refused an audio call. <see cref="AudioException.Error"/> carries it.</summary>
public enum AudioError : byte
{
    /// <summary>The audio memory budget has no room for what the call needs.</summary>
    MemoryBudget = 0,

    /// <summary>The audio data is in a format the engine does not read.</summary>
    UnsupportedFormat = 1,

    /// <summary>The audio data could not be decoded.</summary>
    Decode = 2,

    /// <summary>The position is past the end of the sound.</summary>
    SeekOutOfRange = 3,

    /// <summary>Reading or writing a file or a device stream failed.</summary>
    IO = 4,

    /// <summary>Every voice is in use.</summary>
    NoVoiceSlot = 5,

    /// <summary>The mixer has no such bus, or the bus cannot take the change.</summary>
    InvalidBus = 6,

    /// <summary>The sample rate, channel count or length of the clip is not usable.</summary>
    InvalidClipMetadata = 7,

    /// <summary>The clip has more channels than the engine renders.</summary>
    TooManyChannels = 8,

    /// <summary>The sample rate of the clip is too far from the mixer rate.</summary>
    SampleRateRatioExceeded = 9,

    /// <summary>The queue of commands to the audio thread is full.</summary>
    CommandQueueFull = 10,

    /// <summary>A value is outside what its parameter accepts.</summary>
    InvalidParameter = 11,

    /// <summary>The event, its instance or a setting of it is not usable.</summary>
    InvalidEvent = 12,

    /// <summary>The source graph is not valid.</summary>
    InvalidGraph = 13,

    /// <summary>The audio device or its driver failed.</summary>
    Device = 14,

    /// <summary>The audio device went away.</summary>
    DeviceLost = 15,

    /// <summary>The app may not open the microphone.</summary>
    InputPermission = 16,
}
