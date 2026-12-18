namespace Acacia.Engine.Audio;

public sealed unsafe class MidiFile : IDisposable
{
    private readonly MidiHandle _handle;

    private MidiFile(ulong id) => _handle = new(id);

    public static MidiFile Parse(ReadOnlySpan<byte> bytes, MidiFileOptions? options = null)
    {
        using AudioMemory memory = AudioMemory.FromRuntime();
        return Parse(memory, bytes, options);
    }

    internal static MidiFile Parse(AudioMemory memory, ReadOnlySpan<byte> bytes, MidiFileOptions? options = null)
    {
        ArgumentNullException.ThrowIfNull(memory);
        MidiFileOptions resolved = options ?? new MidiFileOptions();
        resolved.Validate();
        ulong id;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_parse(
                    memory.RequireHandle(),
                    (IntPtr)data,
                    bytes.Length,
                    resolved.MaxBytes,
                    resolved.MaxEvents,
                    resolved.MaxTracks,
                    (IntPtr)(&id)
                ),
                "MIDI file parsing failed"
            );
        return new(id);
    }

    public MidiFileInfo Info
    {
        get
        {
            lock (_handle.Gate)
            {
                FfiMidiFileInfo value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_file_info(_handle.Id, (IntPtr)(&value)),
                    "MIDI file info failed"
                );
                return MidiFileInfo.FromNative(value);
            }
        }
    }

    public MidiFileTrackInfo GetTrack(ushort track)
    {
        lock (_handle.Gate)
        {
            FfiMidiFileTrackInfo value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_track_info(_handle.Id, track, (IntPtr)(&value)),
                "MIDI track info failed"
            );
            return new(value.DurationTicks, value.EventCount);
        }
    }

    private MidiFileEventInfo Read(ushort track, uint index, Span<byte> destination)
    {
        FfiMidiFileEventInfo info;
        fixed (byte* data = destination)
            MidiNative.Count(
                NativeMethods.acacia_audio_midi_file_event(
                    _handle.Id,
                    track,
                    index,
                    (IntPtr)data,
                    destination.Length,
                    (IntPtr)(&info)
                ),
                "MIDI file event read failed"
            );
        return MidiFileEventInfo.FromNative(info);
    }

    public MidiFileEventInfo ReadEvent(ushort track, uint index, Span<byte> destination)
    {
        lock (_handle.Gate)
        {
            var info = Read(track, index, destination);
            if (info.ByteCount > destination.Length)
                throw new ArgumentException("MIDI destination is too short.", nameof(destination));
            return info;
        }
    }

    public MidiFileEvent GetEvent(ushort track, uint index)
    {
        lock (_handle.Gate)
        {
            var info = Read(track, index, Span<byte>.Empty);
            byte[] bytes = new byte[checked((int)info.ByteCount)];
            if (bytes.Length != 0)
                Read(track, index, bytes);
            return new(info, bytes);
        }
    }

    public MidiFileTimeline CreateTimeline(ushort sequence, uint sampleRate)
    {
        lock (_handle.Gate)
        {
            ulong id;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_timeline_create(_handle.Id, sequence, sampleRate, (IntPtr)(&id)),
                "MIDI timeline creation failed"
            );
            return new(id);
        }
    }

    public void Dispose() => _handle.Dispose();
}
