namespace Acacia.Engine.Audio;

public sealed class AudioSpeakerLayout
{
    public static int MaxChannels => ChannelLimit;
    private const int ChannelLimit = 64;
    private readonly AudioSpeaker[] _speakers;
    public int Channels { get; }
    public bool IsDiscrete => _speakers.Length == 0;
    public ReadOnlySpan<AudioSpeaker> Speakers => _speakers;

    public AudioSpeakerLayout(ReadOnlySpan<AudioSpeaker> speakers)
    {
        AudioGuards.RequireParameter(
            speakers.Length is >= 1 and <= 18,
            "channel layout",
            "speaker layout must contain 1..=18 unique speakers"
        );
        uint mask = 0;
        foreach (AudioSpeaker speaker in speakers)
        {
            if (speaker > AudioSpeaker.TopBackRight)
                throw new ArgumentOutOfRangeException(nameof(speakers));
            uint bit = 1u << (int)speaker;
            AudioGuards.RequireParameter((mask & bit) == 0, "channel layout", "speaker layout contains a duplicate");
            mask |= bit;
        }
        _speakers = speakers.ToArray();
        Channels = speakers.Length;
    }

    private AudioSpeakerLayout(int channels)
    {
        RequireChannels(channels);
        Channels = channels;
        _speakers = [];
    }

    public static AudioSpeakerLayout Discrete(int channels) => new(channels);

    public static AudioSpeakerLayout Mono => new([AudioSpeaker.FrontCenter]);
    public static AudioSpeakerLayout Stereo => new([AudioSpeaker.FrontLeft, AudioSpeaker.FrontRight]);
    public static AudioSpeakerLayout Quad =>
        new([AudioSpeaker.FrontLeft, AudioSpeaker.FrontRight, AudioSpeaker.BackLeft, AudioSpeaker.BackRight]);
    public static AudioSpeakerLayout Surround51 =>
        new([
            AudioSpeaker.FrontLeft,
            AudioSpeaker.FrontRight,
            AudioSpeaker.FrontCenter,
            AudioSpeaker.LowFrequency,
            AudioSpeaker.SideLeft,
            AudioSpeaker.SideRight,
        ]);
    public static AudioSpeakerLayout Surround71 =>
        new([
            AudioSpeaker.FrontLeft,
            AudioSpeaker.FrontRight,
            AudioSpeaker.FrontCenter,
            AudioSpeaker.LowFrequency,
            AudioSpeaker.BackLeft,
            AudioSpeaker.BackRight,
            AudioSpeaker.SideLeft,
            AudioSpeaker.SideRight,
        ]);
    public static AudioSpeakerLayout Surround714 =>
        new([
            AudioSpeaker.FrontLeft,
            AudioSpeaker.FrontRight,
            AudioSpeaker.FrontCenter,
            AudioSpeaker.LowFrequency,
            AudioSpeaker.BackLeft,
            AudioSpeaker.BackRight,
            AudioSpeaker.SideLeft,
            AudioSpeaker.SideRight,
            AudioSpeaker.TopFrontLeft,
            AudioSpeaker.TopFrontRight,
            AudioSpeaker.TopBackLeft,
            AudioSpeaker.TopBackRight,
        ]);

    public static AudioSpeakerLayout ForChannels(int channels) =>
        channels switch
        {
            1 => Mono,
            2 => Stereo,
            _ => Discrete(channels),
        };

    public static unsafe AudioSpeakerLayout FromWaveMask(uint mask, int channels)
    {
        RequireChannels(channels);
        FfiAudioSpeakerLayout output = default;
        AudioInterop.Check(
            NativeMethods.acacia_audio_layout_from_wave_mask(mask, (ushort)channels, (IntPtr)(&output)),
            "Speaker mask conversion failed"
        );
        return FromNative(output);
    }

    public unsafe uint? WaveMask
    {
        get
        {
            FfiAudioSpeakerLayout input = ToNative();
            uint mask = 0;
            byte present = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_layout_get_wave_mask((IntPtr)(&input), (IntPtr)(&mask), (IntPtr)(&present)),
                "Speaker mask query failed"
            );
            return present == 0 ? null : mask;
        }
    }

    internal static void RequireChannels(int channels) =>
        AudioGuards.RequireParameter(
            channels is >= 1 and <= ChannelLimit,
            "channel layout",
            "channel count must be in 1..=64"
        );

    internal unsafe FfiAudioSpeakerLayout ToNative()
    {
        FfiAudioSpeakerLayout value = default;
        value.Channels = (ushort)Channels;
        value.SpeakerCount = (ushort)_speakers.Length;
        for (int index = 0; index < _speakers.Length; index++)
            value.Speakers[index] = (byte)_speakers[index];
        return value;
    }

    internal static unsafe AudioSpeakerLayout FromNative(FfiAudioSpeakerLayout value)
    {
        if (value.SpeakerCount == 0)
            return Discrete(value.Channels);
        if (value.SpeakerCount > 18 || value.SpeakerCount != value.Channels)
            throw new InvalidOperationException("Native speaker layout is invalid.");
        Span<AudioSpeaker> speakers = stackalloc AudioSpeaker[value.SpeakerCount];
        for (int index = 0; index < speakers.Length; index++)
            speakers[index] = (AudioSpeaker)value.Speakers[index];
        return new(speakers);
    }
}
