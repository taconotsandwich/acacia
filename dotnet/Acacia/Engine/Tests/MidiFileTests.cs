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
        AudioExceptionTests.Refused<AudioError.MemoryBudget>(() => MidiFile.Parse(memory, bytes));
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue);
        using var file = await Task.Run(() => MidiFile.Parse(memory, bytes), TestContext.Current.CancellationToken);
        ulong fileBytes = memory.Usage().ReservedBytes;
        Assert.True(fileBytes > 0);
        memory.SetLimit(fileBytes);
        AudioExceptionTests.Refused<AudioError.MemoryBudget>(() => file.CreateTimeline(0, 48_000));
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
        Assert.Equal(new MidiFileDivision.TicksPerQuarter(96), file.Info.Division);
        Assert.Equal((ushort)1, file.Info.TrackCount);
        Assert.Equal((ushort)1, file.Info.SequenceCount);
        Assert.Equal(new MidiFileTrackInfo(192, 3), file.GetTrack(0));
        var note = file.GetEvent(0, 1);
        Assert.Equal(96ul, note.Tick);
        MidiMessage message = Assert.IsType<MidiFileEventKind.Channel>(note.Kind).Message;
        Assert.Equal(new byte[] { 0x92, 61, 90 }, message.ToArray());
        message.ToArray()[1] = 1;
        Assert.Equal((byte)61, message.Bytes[1]);
        Assert.Equal(new MidiFileEventKind.Meta(0x2f, default), file.GetEvent(0, 2).Kind);
        using var timeline = file.CreateTimeline(0, 48_000);
        file.Dispose();
        Assert.Throws<ObjectDisposedException>(() => file.Info);
        Assert.Throws<ObjectDisposedException>(() => file.GetEvent(0, 0));
        Assert.Equal(new MidiFileTimelineInfo(48_000, 48_000, 3, 0), timeline.Info);
        Assert.Equal(24_000ul, timeline.GetEvent(1).Sample);
        Assert.Equal(note, timeline.GetEvent(1).Event);
        Assert.Equal(note.GetHashCode(), timeline.GetEvent(1).Event.GetHashCode());
        Assert.NotEqual(timeline.GetEvent(0).Event.Kind, timeline.GetEvent(1).Event.Kind);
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
        Assert.Equal(new MidiFileEventKind.SystemExclusive(true, new byte[] { 0x43 }), first.Event.Kind);
        var continuation = timeline.GetEvent(1);
        Assert.Equal(24_000ul, continuation.Sample);
        Assert.Equal(new MidiFileEventKind.SystemExclusive(false, new byte[] { 1, 0xf7 }), continuation.Event.Kind);
        Assert.Equal(
            new MidiFileEventKind.SystemExclusive(false, new byte[] { 0xf8 }),
            timeline.GetEvent(2).Event.Kind
        );
        var meta = timeline.GetEvent(3).Event;
        Assert.Equal(new MidiFileEventKind.Meta(0x70, new byte[] { 0xff, 0x80 }), meta.Kind);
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
        Assert.Equal(new MidiFileDivision.TimeCode(MidiFrameRate.DropFrame30, 10), smpte.Info.Division);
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
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => MidiFile.Parse(memory, bytes, options));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            MidiFile.Parse(memory, bytes, new MidiFileOptions { MaxEvents = 1 })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            MidiFile.Parse(memory, bytes, new MidiFileOptions { MaxBytes = 14 })
        );
        for (int length = 0; length < bytes.Length; length++)
        {
            int count = length;
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                MidiFile.Parse(memory, bytes.AsSpan(0, count))
            );
        }
        using var file = MidiFile.Parse(memory, bytes);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => file.GetTrack(1));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => file.GetEvent(0, 2));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => file.CreateTimeline(1, 48_000));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => file.CreateTimeline(0, 0));
        using var timeline = file.CreateTimeline(0, 48_000);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => timeline.GetEvent(2));
        Assert.Throws<InvalidOperationException>(() => timeline.CreatePlayback(0));
    }
}
