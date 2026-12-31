using System.Buffers.Binary;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class MidiFileTests
{
    [Fact]
    public async Task ExplicitMemoryAdmitsWorkerParsingAndRetainsTimelineStorage()
    {
        using var memory = AudioMemory.Create();
        byte[] bytes = Bytes(0, 96, [0, 0x90, 60, 100, 96, 0xff, 0x2f, 0]);
        memory.SetLimit(0);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () => MidiFile.Parse(memory, bytes));
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue);
        using var file = await Task.Run(() => MidiFile.Parse(memory, bytes), TestContext.Current.CancellationToken);
        ulong fileBytes = memory.Usage().ReservedBytes;
        Assert.True(fileBytes > 0);
        memory.SetLimit(fileBytes);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () => file.CreateTimeline(0, 48_000));
        Assert.Equal(fileBytes, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue);
        using var timeline = file.CreateTimeline(0, 48_000);
        ulong total = memory.Usage().ReservedBytes;
        Assert.True(total > fileBytes);
        file.Dispose();
        Assert.Equal(total, memory.Usage().ReservedBytes);
        Assert.Equal(2u, timeline.Info.EventCount);
        timeline.Dispose();
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        Assert.Throws<ArgumentNullException>(() => MidiFile.Parse(null!, bytes));
        memory.Dispose();
        Assert.Throws<ObjectDisposedException>(() => MidiFile.Parse(memory, bytes));
    }

    private static byte[] Bytes(ushort format, ushort division, params byte[][] tracks)
    {
        using var stream = new MemoryStream();
        void Chunk(ReadOnlySpan<byte> name, ReadOnlySpan<byte> payload)
        {
            stream.Write(name);
            Span<byte> length = stackalloc byte[4];
            BinaryPrimitives.WriteUInt32BigEndian(length, (uint)payload.Length);
            stream.Write(length);
            stream.Write(payload);
        }
        Span<byte> header = stackalloc byte[6];
        BinaryPrimitives.WriteUInt16BigEndian(header, format);
        BinaryPrimitives.WriteUInt16BigEndian(header[2..], (ushort)tracks.Length);
        BinaryPrimitives.WriteUInt16BigEndian(header[4..], division);
        Chunk("MThd"u8, header);
        foreach (var track in tracks)
            Chunk("MTrk"u8, track);
        return stream.ToArray();
    }

    [Fact]
    public void FileOwnsDataAndTimelineSurvivesDisposalWithRunningStatusAndEndSilence()
    {
        using var memory = AudioMemory.Create();
        byte[] source = Bytes(0, 96, [0, 0x92, 60, 100, 96, 61, 90, 96, 0xff, 0x2f, 0]);
        using var file = MidiFile.Parse(memory, source);
        Array.Fill(source, (byte)0);
        Assert.Equal(MidiFileFormat.SingleTrack, file.Info.Format);
        Assert.Equal((ushort)96, file.Info.Division.TicksPerQuarter);
        Assert.Equal(MidiFileDivisionKind.TicksPerQuarter, file.Info.Division.Kind);
        Assert.Null(file.Info.Division.FrameRate);
        Assert.Null(file.Info.Division.TicksPerFrame);
        Assert.Equal((ushort)1, file.Info.TrackCount);
        Assert.Equal((ushort)1, file.Info.SequenceCount);
        Assert.Equal(new MidiFileTrackInfo(192, 3), file.GetTrack(0));
        var note = file.GetEvent(0, 1);
        Assert.Equal(new MidiFileEventInfo(96, 3, MidiFileEventKind.Channel, 0), note.Info);
        Assert.Equal(96ul, note.Tick);
        Assert.Equal(MidiFileEventKind.Channel, note.Kind);
        Assert.Equal(new byte[] { 0x92, 61, 90 }, note.ToArray());
        byte[] copy = note.ToArray();
        copy[1] = 1;
        Assert.Equal((byte)61, note.Bytes[1]);
        byte[] shortBuffer = [0xa5, 0xa5];
        Assert.Throws<ArgumentException>(() => file.ReadEvent(0, 1, shortBuffer));
        Assert.Equal(new byte[] { 0xa5, 0xa5 }, shortBuffer);
        Assert.Equal((byte)0x2f, file.ReadEvent(0, 2, Span<byte>.Empty).MetaType);
        using var timeline = file.CreateTimeline(0, 48_000);
        file.Dispose();
        Assert.Throws<ObjectDisposedException>(() => file.Info);
        Assert.Throws<ObjectDisposedException>(() => file.GetEvent(0, 0));
        Assert.Equal(new MidiFileTimelineInfo(48_000, 48_000, 3, 0), timeline.Info);
        Assert.Equal(24_000ul, timeline.GetEvent(1).Sample);
        Assert.Equal(note.ToArray(), timeline.GetEvent(1).Event.ToArray());
        Assert.Throws<ArgumentException>(() => timeline.ReadEvent(1, shortBuffer));
        Assert.Equal(new byte[] { 0xa5, 0xa5 }, shortBuffer);
        Span<byte> destination = stackalloc byte[3];
        Assert.Equal(note.Info, timeline.ReadEvent(1, destination).Event);
        Assert.Equal(note.ToArray(), destination.ToArray());
        Assert.Empty(timeline.GetEvent(2).Event.ToArray());
        timeline.Dispose();
        Assert.Throws<ObjectDisposedException>(() => timeline.GetEvent(0));
    }

    [Fact]
    public void TimedSysExFragmentsEscapeBytesAndUnknownMetadataRemainRaw()
    {
        using var memory = AudioMemory.Create();
        using var file = MidiFile.Parse(
            memory,
            Bytes(
                0,
                96,
                [
                    0,
                    0xf0,
                    1,
                    0x43,
                    96,
                    0xf7,
                    2,
                    1,
                    0xf7,
                    0,
                    0xf7,
                    1,
                    0xf8,
                    0,
                    0xff,
                    0x70,
                    2,
                    0xff,
                    0x80,
                    0,
                    0xff,
                    0x2f,
                    0,
                ]
            )
        );
        using var timeline = file.CreateTimeline(0, 48_000);
        var first = timeline.GetEvent(0);
        Assert.True(first.Event.Info.StartsMessage);
        Assert.Null(first.Event.Info.MetaType);
        Assert.Equal(new byte[] { 0x43 }, first.Event.ToArray());
        var continuation = timeline.GetEvent(1);
        Assert.Equal(24_000ul, continuation.Sample);
        Assert.False(continuation.Event.Info.StartsMessage);
        Assert.Equal(new byte[] { 1, 0xf7 }, continuation.Event.ToArray());
        Assert.Equal(new byte[] { 0xf8 }, timeline.GetEvent(2).Event.ToArray());
        var meta = timeline.GetEvent(3).Event;
        Assert.Equal((byte)0x70, meta.Info.MetaType);
        Assert.Equal(new byte[] { 0xff, 0x80 }, meta.ToArray());
    }

    [Fact]
    public void IndependentSequencesAndSmpteDropFrameRetainTheirTimeBases()
    {
        using var memory = AudioMemory.Create();
        using var file = MidiFile.Parse(
            memory,
            Bytes(
                2,
                96,
                [0, 0x90, 60, 100, 96, 0xff, 0x2f, 0],
                [0, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, 0, 0x91, 62, 100, 96, 0xff, 0x2f, 0]
            )
        );
        Assert.Equal(MidiFileFormat.IndependentSequences, file.Info.Format);
        Assert.Equal((ushort)2, file.Info.SequenceCount);
        using var first = file.CreateTimeline(0, 48_000);
        using var second = file.CreateTimeline(1, 48_000);
        Assert.Equal(24_000ul, first.Info.DurationFrames);
        Assert.Equal(48_000ul, second.Info.DurationFrames);
        Assert.Equal((ushort)1, second.GetEvent(1).Track);
        using var smpte = MidiFile.Parse(memory, Bytes(0, 0xe30a, [0x82, 0x2c, 0xff, 0x2f, 0]));
        Assert.Equal(MidiFileDivisionKind.TimeCode, smpte.Info.Division.Kind);
        Assert.Null(smpte.Info.Division.TicksPerQuarter);
        Assert.Equal(MidiFrameRate.DropFrame30, smpte.Info.Division.FrameRate);
        Assert.Equal((byte)10, smpte.Info.Division.TicksPerFrame);
        using var fixedTime = smpte.CreateTimeline(0, 30_000);
        Assert.Equal(30_030ul, fixedTime.Info.DurationFrames);
    }

    [Fact]
    public void LimitsMalformedFilesInvalidIndicesAndMissingRuntimeReportErrors()
    {
        using var memory = AudioMemory.Create();
        byte[] bytes = Bytes(0, 96, [0, 0x90, 60, 100, 0, 0xff, 0x2f, 0]);
        foreach (
            var options in new[]
            {
                new MidiFileOptions { MaxBytes = 13 },
                new MidiFileOptions { MaxBytes = uint.MaxValue },
                new MidiFileOptions { MaxEvents = 0 },
                new MidiFileOptions { MaxEvents = uint.MaxValue },
                new MidiFileOptions { MaxTracks = 0 },
            }
        )
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => MidiFile.Parse(memory, bytes, options));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiFile.Parse(memory, bytes, new MidiFileOptions { MaxEvents = 1 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiFile.Parse(memory, bytes, new MidiFileOptions { MaxBytes = 14 })
        );
        for (int length = 0; length < bytes.Length; length++)
        {
            int count = length;
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                MidiFile.Parse(memory, bytes.AsSpan(0, count))
            );
        }
        using var file = MidiFile.Parse(memory, bytes);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => file.GetTrack(1));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => file.GetEvent(0, 2));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => file.CreateTimeline(1, 48_000));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => file.CreateTimeline(0, 0));
        using var timeline = file.CreateTimeline(0, 48_000);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => timeline.GetEvent(2));
        Assert.Throws<InvalidOperationException>(() => timeline.CreatePlayback(0));
    }
}
