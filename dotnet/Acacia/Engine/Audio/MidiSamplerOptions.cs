namespace Acacia.Engine.Audio;

public readonly record struct MidiSamplerOptions
{
    private readonly int? _maxVoices;
    private readonly ushort? _drumChannels;
    private readonly int? _maxMessageBytes;
    private readonly MidiQueueOptions? _queue;

    private static MidiQueueOptions DefaultQueue => new() { Capacity = 128, MaxBytes = 65_536 };

    public int MaxVoices
    {
        get => _maxVoices ?? 32;
        init => _maxVoices = Unset.Store<int>(value, 32);
    }
    public ushort DrumChannels
    {
        get => _drumChannels ?? 1 << 9;
        init => _drumChannels = Unset.Store<ushort>(value, 1 << 9);
    }
    public byte DeviceId { get; init; }
    public bool Looping { get; init; }

    /// <summary>The queue of waiting messages: 128 of them and 64 KiB when unset.</summary>
    public MidiQueueOptions Queue
    {
        get => _queue ?? DefaultQueue;
        init => _queue = Unset.Store(value, DefaultQueue);
    }
    public int MaxMessageBytes
    {
        get => _maxMessageBytes ?? 1024;
        init => _maxMessageBytes = Unset.Store<int>(value, 1024);
    }

    internal FfiMidiSamplerOptions ToNative()
    {
        Queue.Validate();
        AudioGuards.RequireParameter(
            MaxVoices is >= 1 and <= 256
                && DeviceId <= 126
                && MaxMessageBytes is >= 3 and <= 1_048_576
                && (long)Queue.Capacity * MaxMessageBytes <= 67_108_864,
            "MIDI sampler",
            "requires 1..=256 voices, device ID 0..=126, decoder capacity 3..=1048576 bytes and at most 64 MiB "
                + "of retained messages"
        );
        return new()
        {
            MaxVoices = (ushort)MaxVoices,
            DrumChannels = DrumChannels,
            DeviceId = DeviceId,
            Looping = Looping ? (byte)1 : (byte)0,
            QueueCapacity = (uint)Queue.Capacity,
            QueueMaxBytes = (uint)Queue.MaxBytes,
            MaxMessageBytes = (uint)MaxMessageBytes,
        };
    }

    internal static MidiSamplerOptions FromNative(FfiMidiSamplerOptions value) =>
        new()
        {
            MaxVoices = value.MaxVoices,
            DrumChannels = value.DrumChannels,
            DeviceId = value.DeviceId,
            Looping = value.Looping != 0,
            Queue = new() { Capacity = (int)value.QueueCapacity, MaxBytes = (int)value.QueueMaxBytes },
            MaxMessageBytes = (int)value.MaxMessageBytes,
        };
}
