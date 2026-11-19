namespace Acacia.Engine;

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
        if (MaxVoices is 0 or > 256) throw new ArgumentOutOfRangeException(nameof(MaxVoices));
        if (DeviceId > 126) throw new ArgumentOutOfRangeException(nameof(DeviceId));
        if (MaxMessageBytes is < 3 or > 1_048_576) throw new ArgumentOutOfRangeException(nameof(MaxMessageBytes));
        if ((ulong)Queue.Capacity * MaxMessageBytes > 67_108_864)
            throw new ArgumentOutOfRangeException(nameof(Queue), "Retained MIDI messages exceed 64 MiB.");
        return new() { MaxVoices = MaxVoices, DrumChannels = DrumChannels, DeviceId = DeviceId,
            Looping = Looping ? (byte)1 : (byte)0, QueueCapacity = Queue.Capacity,
            QueueMaxBytes = Queue.MaxBytes, MaxMessageBytes = MaxMessageBytes };
    }

    internal static MidiSamplerOptions FromNative(FfiMidiSamplerOptions value) => new()
    {
        MaxVoices = value.MaxVoices, DrumChannels = value.DrumChannels, DeviceId = value.DeviceId,
        Looping = value.Looping != 0, Queue = new() { Capacity = value.QueueCapacity, MaxBytes = value.QueueMaxBytes },
        MaxMessageBytes = value.MaxMessageBytes,
    };
}

public readonly record struct MidiSamplerStatus(ulong PositionFrames, ulong LoopCount,
    uint ActiveNotes, uint PendingMessages, ulong Messages, ulong UnsupportedMessages,
    ulong MalformedMessages, ulong OversizedMessages, ulong StolenNotes, ulong DroppedNotes,
    ulong UnmappedNotes, ulong RejectedMessages, ulong LateMessages)
{
    internal static MidiSamplerStatus FromNative(FfiMidiSamplerStatus value) => new(
        value.PositionFrames, value.LoopCount, value.ActiveNotes, value.PendingMessages,
        value.Messages, value.UnsupportedMessages, value.MalformedMessages, value.OversizedMessages,
        value.StolenNotes, value.DroppedNotes, value.UnmappedNotes, value.RejectedMessages, value.LateMessages);
}

public sealed unsafe class MidiSamplerMonitor : IDisposable
{
    private readonly MidiHandle _handle;
    internal MidiSamplerMonitor(ulong id) => _handle = new(id);

    public MidiSamplerStatus Read()
    {
        lock (_handle.Gate)
        {
            FfiMidiSamplerStatus value;
            AudioInterop.Check(NativeMethods.acacia_audio_midi_monitor_read(_handle.Id, (IntPtr)(&value)),
                "MIDI sampler monitor read failed");
            return MidiSamplerStatus.FromNative(value);
        }
    }

    public void Dispose() => _handle.Dispose();
}
