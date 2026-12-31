namespace Acacia.Engine.Audio;

public readonly record struct MidiSamplerOptions
{
    public MidiSamplerOptions() { }

    public ushort MaxVoices { get; init; } = 32;
    public ushort DrumChannels { get; init; } = 1 << 9;
    public byte DeviceId { get; init; } = 0;
    public bool Looping { get; init; } = false;
    public MidiQueueOptions Queue { get; init; } = new() { Capacity = 128, MaxBytes = 65_536 };
    public uint MaxMessageBytes { get; init; } = 1024;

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
