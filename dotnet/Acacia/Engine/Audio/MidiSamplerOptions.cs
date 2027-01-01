namespace Acacia.Engine.Audio;

public readonly record struct MidiSamplerOptions
{
    private readonly ushort? _maxVoices;
    private readonly ushort? _drumChannels;
    private readonly uint? _maxMessageBytes;
    private readonly MidiQueueOptions? _queue;

    private static MidiQueueOptions DefaultQueue => new() { Capacity = 128, MaxBytes = 65_536 };

    public ushort MaxVoices
    {
        get => _maxVoices ?? 32;
        init => _maxVoices = AudioUnset.Store<ushort>(value, 32);
    }
    public ushort DrumChannels
    {
        get => _drumChannels ?? 1 << 9;
        init => _drumChannels = AudioUnset.Store<ushort>(value, 1 << 9);
    }
    public byte DeviceId { get; init; }
    public bool Looping { get; init; }

    /// <summary>The queue of waiting messages: 128 of them and 64 KiB when unset.</summary>
    public MidiQueueOptions Queue
    {
        get => _queue ?? DefaultQueue;
        init => _queue = AudioUnset.Store(value, DefaultQueue);
    }
    public uint MaxMessageBytes
    {
        get => _maxMessageBytes ?? 1024;
        init => _maxMessageBytes = AudioUnset.Store<uint>(value, 1024);
    }

    internal FfiMidiSamplerOptions ToNative()
    {
        Queue.Validate();
        AudioGuards.RequireParameter(
            MaxVoices is >= 1 and <= 256
                && DeviceId <= 126
                && MaxMessageBytes is >= 3 and <= 1_048_576
                && (ulong)Queue.Capacity * MaxMessageBytes <= 67_108_864,
            "MIDI sampler",
            "requires 1..=256 voices, device ID 0..=126, decoder capacity 3..=1048576 bytes and at most 64 MiB "
                + "of retained messages"
        );
        return new()
        {
            MaxVoices = MaxVoices,
            DrumChannels = DrumChannels,
            DeviceId = DeviceId,
            Looping = Looping ? (byte)1 : (byte)0,
            QueueCapacity = Queue.Capacity,
            QueueMaxBytes = Queue.MaxBytes,
            MaxMessageBytes = MaxMessageBytes,
        };
    }

    internal static MidiSamplerOptions FromNative(FfiMidiSamplerOptions value) =>
        new()
        {
            MaxVoices = value.MaxVoices,
            DrumChannels = value.DrumChannels,
            DeviceId = value.DeviceId,
            Looping = value.Looping != 0,
            Queue = new() { Capacity = value.QueueCapacity, MaxBytes = value.QueueMaxBytes },
            MaxMessageBytes = value.MaxMessageBytes,
        };
}
