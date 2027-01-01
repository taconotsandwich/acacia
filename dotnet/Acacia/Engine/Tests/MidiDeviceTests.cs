using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class MidiDeviceTests
{
    [Fact]
    public void NativeAccessStatusAndRequestsWorkWithoutAnAudioWorld()
    {
        MidiAccessStatus status = MidiDevices.AccessStatus;
        Assert.Equal(MidiAccessState.Granted, status.State);
        Assert.True(status.SysExEnabled);
        Assert.Null(status.LastError);
        MidiDevices.RequestAccess();
        MidiDevices.RequestAccess(true);
        Assert.Equal(status, MidiDevices.AccessStatus);
        Assert.Throws<ArgumentOutOfRangeException>(() => MidiDevices.List((MidiDirection)255));
    }

    [Fact]
    public void DeviceOpenValidatesMemoryBoundsAndNeedsAnAudioWorld()
    {
        foreach (
            var options in new[]
            {
                new MidiInputOptions { Capacity = 0 },
                new MidiInputOptions { Capacity = 65_537 },
                new MidiInputOptions { MaxMessageBytes = 2 },
                new MidiInputOptions { MaxMessageBytes = 1_048_577 },
                new MidiInputOptions { Capacity = 65_536, MaxMessageBytes = 1_048_576 },
            }
        )
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => MidiInput.Open("missing", options));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            MidiOutput.Open("missing", new MidiQueueOptions { MaxBytes = 0 })
        );
        Assert.Throws<ArgumentException>(() => MidiInput.Open(""));
        Assert.Throws<ArgumentException>(() => MidiOutput.Open(""));
        Assert.Throws<InvalidOperationException>(() => MidiInput.Open("missing"));
        Assert.Throws<InvalidOperationException>(() => MidiOutput.Open("missing"));
    }

    [Fact]
    public void DeviceDisposalAndFailedQueriesDoNotLeaveUsableHandles()
    {
        var handle = new MidiDeviceHandle(ulong.MaxValue);
        Assert.Throws<InvalidOperationException>(() => handle.Close());
        Assert.Throws<InvalidOperationException>(() => handle.Text(0));
        Assert.Throws<InvalidOperationException>(() => handle.Dispose());
        Assert.Throws<ObjectDisposedException>(() => handle.Close());
        Assert.Throws<ObjectDisposedException>(() => handle.Text(0));
        handle.Dispose();
    }
}
