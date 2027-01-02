using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioFileRecordingTests
{
    [Fact]
    public void FileRecordingStatusPreservesNativeCountersAndLayout()
    {
        Assert.Equal(48, Marshal.SizeOf<FfiAudioFileRecordingStatus>());
        Assert.Equal(
            24,
            Marshal
                .OffsetOf<FfiAudioFileRecordingStatus>(nameof(FfiAudioFileRecordingStatus.QueueDroppedFrames))
                .ToInt32()
        );
        Assert.Equal(
            40,
            Marshal.OffsetOf<FfiAudioFileRecordingStatus>(nameof(FfiAudioFileRecordingStatus.Finished)).ToInt32()
        );
        var native = new FfiAudioFileRecordingStatus
        {
            Frames = 1ul << 40,
            MaxFrames = 1ul << 41,
            DroppedFrames = 8,
            QueueDroppedFrames = 3,
            Discontinuities = 2,
            Finished = 1,
            LimitReached = 0,
            HasError = 1,
        };
        Assert.Equal(
            new AudioFileRecordingStatus(1ul << 40, 1ul << 41, 8, 3, 2, true, false, "disk full"),
            AudioFileRecordingStatus.FromNative(native, "disk full")
        );
    }

    [Fact]
    public void FileRecordingTimelineReadsTheRustGeneratedFixtureAndKeepsClockProvenance()
    {
        using var fixture = JsonDocument.Parse(
            File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Fixtures", "audio-file-recording-events.json"))
        );
        var events = fixture
            .RootElement.EnumerateArray()
            .Select(value => AudioFileRecordingEvent.Parse(value.GetRawText()))
            .ToArray();
        var header = Assert.IsType<AudioFileRecordingEvent.Header>(events[0]);
        Assert.Equal(new AudioPcmFormat(48_000, 2), header.Format);
        Assert.Equal(16ul, header.MaxFrames);
        var first = Assert.IsType<AudioFileRecordingEvent.Frames>(events[1]);
        Assert.Equal(
            new AudioPcmRead(2, 100, 1_000_000_000, 500, 96_000, 0, false, AudioTimestampSource.Host),
            first.Read
        );
        var gap = Assert.IsType<AudioFileRecordingEvent.Frames>(events[2]);
        Assert.Equal(2ul, gap.FileFrame);
        Assert.Equal(5ul, gap.Read.DroppedFrames);
        Assert.True(gap.Read.Discontinuous);
        var finished = Assert.IsType<AudioFileRecordingEvent.Finished>(events[3]);
        Assert.Equal(new AudioFileRecordingStatus(3, 16, 5, 0, 1, true, false, null), finished.Status);
        Assert.Throws<JsonException>(() => AudioFileRecordingEvent.Parse("{\"event\":\"frames\"}"));
        Assert.Throws<JsonException>(() => AudioFileRecordingEvent.Parse("{\"event\":\"frames\","));
    }

    [Fact]
    public void FileRecordingRejectsInvalidOptionsBeforeCallingNativeCode()
    {
        var session = new AudioInputSession(1);
        Assert.Throws<ArgumentException>(() => session.StartFileRecording(""));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            session.StartFileRecording("take.wav", new AudioFileRecordingOptions { BufferMs = 0 })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            session.StartFileRecording("take.wav", new AudioFileRecordingOptions { MaxFrames = 0 })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            session.StartFileRecording("take.wav", new AudioFileRecordingOptions { Format = (AudioCaptureFormat)3 })
        );
        Assert.Equal("中文 歌詞.wav.timing.jsonl", AudioFileRecording.TimingPath("中文 歌詞.wav"));
    }
}
