namespace Acacia.Engine;

public enum MidiFileFormat : byte { SingleTrack, SimultaneousTracks, IndependentSequences }
public enum MidiFrameRate : byte { Fps24, Fps25, DropFrame30, Fps30 }
public enum MidiFileEventKind : byte { Channel, SystemExclusive, Meta }

public readonly record struct MidiFileOptions
{
    public MidiFileOptions() { }
    public uint MaxBytes { get; init; } = 67_108_864;
    public uint MaxEvents { get; init; } = 1_048_576;
    public ushort MaxTracks { get; init; } = 1024;
    internal void Validate()
    {
        if (MaxBytes is < 14 or > 67_108_864) throw new ArgumentOutOfRangeException(nameof(MaxBytes));
        if (MaxEvents is 0 or > 1_048_576) throw new ArgumentOutOfRangeException(nameof(MaxEvents));
        if (MaxTracks == 0) throw new ArgumentOutOfRangeException(nameof(MaxTracks));
    }
}

public readonly record struct MidiFileDivision
{
    public ushort Raw { get; }
    internal MidiFileDivision(ushort raw) => Raw = raw;
    public bool IsTimeCode => (Raw & 0x8000) != 0;
    public ushort? TicksPerQuarter => IsTimeCode ? null : Raw;
    public byte? TicksPerFrame => IsTimeCode ? (byte)(Raw & 0xff) : null;
    public MidiFrameRate? FrameRate => !IsTimeCode ? null : (Raw >> 8) switch
    {
        232 => MidiFrameRate.Fps24,
        231 => MidiFrameRate.Fps25,
        227 => MidiFrameRate.DropFrame30,
        226 => MidiFrameRate.Fps30,
        _ => throw new InvalidOperationException("Invalid MIDI time-code division.")
    };
}

public readonly record struct MidiFileInfo(MidiFileFormat Format, MidiFileDivision Division,
    ushort TrackCount, ushort SequenceCount)
{
    internal static MidiFileInfo FromNative(FfiMidiFileInfo value) =>
        new((MidiFileFormat)value.Format, new(value.Division), value.Tracks, value.Sequences);
}
public readonly record struct MidiFileTrackInfo(ulong DurationTicks, uint EventCount);
public readonly record struct MidiFileTimelineInfo(ulong DurationFrames, uint SampleRate, uint EventCount, ushort Sequence)
{
    internal static MidiFileTimelineInfo FromNative(FfiMidiFileTimelineInfo value) =>
        new(value.DurationFrames, value.SampleRate, value.EventCount, value.Sequence);
}
public readonly record struct MidiFileEventInfo(ulong Tick, uint ByteCount, MidiFileEventKind Kind, byte Detail)
{
    public bool StartsMessage => Kind == MidiFileEventKind.SystemExclusive && Detail != 0;
    public byte? MetaType => Kind == MidiFileEventKind.Meta ? Detail : null;
    internal static MidiFileEventInfo FromNative(FfiMidiFileEventInfo value) =>
        new(value.Tick, value.ByteCount, (MidiFileEventKind)value.Kind, value.Detail);
}
public sealed class MidiFileEvent
{
    private readonly byte[] _bytes;
    public MidiFileEventInfo Info { get; }
    public ReadOnlySpan<byte> Bytes => _bytes;
    public byte[] ToArray() => (byte[])_bytes.Clone();
    internal MidiFileEvent(MidiFileEventInfo info, byte[] bytes) { Info = info; _bytes = bytes; }
}
public readonly record struct MidiFileTimedInfo(ulong Sample, ushort Track, MidiFileEventInfo Event)
{
    internal static MidiFileTimedInfo FromNative(FfiMidiFileTimedInfo value) =>
        new(value.Sample, value.Track, MidiFileEventInfo.FromNative(value.Event));
}
public sealed record MidiFileTimedEvent(ulong Sample, ushort Track, MidiFileEvent Event);
public readonly record struct MidiFileDispatchInfo(ulong ScheduledSample, ulong ActualSample,
    ulong Iteration, MidiFileTimedInfo Timed)
{
    internal static MidiFileDispatchInfo FromNative(FfiMidiFileDispatchInfo value) =>
        new(value.ScheduledSample, value.ActualSample, value.Iteration, MidiFileTimedInfo.FromNative(value.Timed));
}
public sealed record MidiFileDispatch(ulong ScheduledSample, ulong ActualSample,
    ulong Iteration, MidiFileTimedEvent Event);
public readonly record struct MidiFilePlaybackStatus(ulong PositionFrame, ulong Iteration, ulong Dispatched,
    ulong Late, bool Active, bool Paused, bool Looping, bool Finished, bool Stopped)
{
    internal static MidiFilePlaybackStatus FromNative(FfiMidiFilePlaybackStatus value) =>
        new(value.PositionFrame, value.Iteration, value.Dispatched, value.Late,
            (value.Flags & 1) != 0, (value.Flags & 2) != 0, (value.Flags & 4) != 0,
            (value.Flags & 8) != 0, (value.Flags & 16) != 0);
}

internal sealed class MidiFileHandle : IDisposable
{
    internal object Gate { get; } = new();
    private ulong _id;
    internal MidiFileHandle(ulong id) => _id = id;
    internal ulong Id
    {
        get { ObjectDisposedException.ThrowIf(_id == 0, this); return _id; }
    }
    public void Dispose()
    {
        lock (Gate)
        {
            if (_id == 0) return;
            ulong id = _id;
            _id = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_midi_release(id), "MIDI file handle release failed");
        }
    }
}
