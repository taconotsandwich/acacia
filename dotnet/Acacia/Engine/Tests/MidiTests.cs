using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class MidiTests
{
    [Fact]
    public void MessageOwnsValidatedBytesAndReportsChannelAndSysEx()
    {
        byte[] source = [0x92, 60, 100];
        var message = new MidiMessage(source.AsSpan());
        source[1] = 1;
        Assert.Equal(new byte[] { 0x92, 60, 100 }, message.ToArray());
        byte[] copy = message.ToArray();
        copy[2] = 0;
        Assert.Equal((byte)100, message.Bytes[2]);
        Assert.Equal((byte)2, message.Channel);
        Assert.False(message.IsSysEx);
        var sysex = new MidiMessage(new byte[] { 0xf0, 1, 2, 0xf7 }.AsSpan());
        Assert.True(sysex.IsSysEx);
        Assert.Null(sysex.Channel);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new MidiMessage(new byte[] { 0x90, 60 }.AsSpan())
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => new MidiMessage(ReadOnlySpan<byte>.Empty));
    }

    [Fact]
    public void DecoderPreservesFragmentsRunningStatusAndBoundedSysEx()
    {
        using var decoder = new MidiDecoder(8);
        var messages = new List<byte[]>();
        void Emit(ReadOnlySpan<byte> bytes) => messages.Add(bytes.ToArray());
        decoder.Push(new byte[] { 0x90, 60 }, Emit);
        Assert.Empty(messages);
        decoder.Push(new byte[] { 0xf8, 100, 61, 101 }, Emit);
        Assert.Equal(new byte[] { 0xf8 }, messages[0]);
        Assert.Equal(new byte[] { 0x90, 60, 100 }, messages[1]);
        Assert.Equal(new byte[] { 0x90, 61, 101 }, messages[2]);
        decoder.Push(new byte[] { 0xf0, 1, 2 }, Emit);
        decoder.Push(new byte[] { 0xfa, 3, 0xf7 }, Emit);
        Assert.Equal(new byte[] { 0xfa }, messages[3]);
        Assert.Equal(new byte[] { 0xf0, 1, 2, 3, 0xf7 }, messages[4]);
        decoder.Push(new byte[] { 0xf0, 1, 2, 3, 4, 5, 6, 7, 8, 0xf7 }, Emit);
        Assert.Equal(1ul, decoder.Status.Oversized);
        decoder.Push(new byte[] { 0x90, 60 }, Emit);
        decoder.Reset();
        Assert.Equal(new MidiDecoderStatus(5, 1, 1, 0), decoder.Status);
    }

    [Fact]
    public void DecoderCallbackFailuresAndReentryDoNotCorruptOwnership()
    {
        var decoder = new MidiDecoder(8);
        Assert.Throws<InvalidOperationException>(() => decoder.Push(new byte[] { 0xf8 }, _ => decoder.Reset()));
        Assert.Throws<InvalidOperationException>(() => decoder.Push(new byte[] { 0xf8 }, _ => decoder.Dispose()));
        Assert.Throws<InvalidOperationException>(() =>
            decoder.Push(new byte[] { 0xf8 }, _ => decoder.Push(new byte[] { 0xfa }, _ => { }))
        );
        Assert.Throws<ApplicationException>(() =>
            decoder.Push(new byte[] { 0xf8 }, _ => throw new ApplicationException("test callback"))
        );
        byte[]? received = null;
        decoder.Push(new byte[] { 0x90, 60, 100 }, message => received = message.ToArray());
        Assert.Equal(new byte[] { 0x90, 60, 100 }, received);
        decoder.Dispose();
        Assert.Throws<ObjectDisposedException>(() => decoder.Status);
        Assert.Throws<ObjectDisposedException>(() => decoder.Push(Array.Empty<byte>(), _ => { }));
        decoder.Dispose();
    }

    [Fact]
    public void SchedulerValidatesBudgetsAndRequiresAnAudioRuntime()
    {
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new MidiScheduler(new MidiQueueOptions { Capacity = 0 })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new MidiScheduler(new MidiQueueOptions { MaxBytes = 0 })
        );
        Assert.Throws<InvalidOperationException>(() => new MidiScheduler());
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => new MidiDecoder(2));
    }
}
