using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class MidiSamplerTests
{
    private static MidiSampleBank Bank()
    {
        using var memory = AudioMemory.Create();
        using var sample = RuntimeAudioClip.Buffered([0.25f, -0.25f, 0.5f, -0.5f], channels: 1);
        return new MidiSampleBank(
            memory,
            [sample.Asset],
            [new MidiInstrument { Regions = [new MidiRegion { SampleOptions = new() { LoopRegion = new(0, 4) } }] }]
        );
    }

    [Fact]
    public void SamplerOptionsPreserveLimitsAndRejectInvalidAllocationsBeforePlayback()
    {
        var options = new MidiSamplerOptions
        {
            MaxVoices = 64,
            DrumChannels = 3,
            DeviceId = 17,
            Looping = true,
            Queue = new() { Capacity = 12, MaxBytes = 4096 },
            MaxMessageBytes = 256,
        };
        Assert.Equal(options, MidiSamplerOptions.FromNative(options.ToNative()));
        Assert.Equal(20, Marshal.SizeOf<FfiMidiSamplerOptions>());
        Assert.Equal(96, Marshal.SizeOf<FfiMidiSamplerStatus>());
        using var bank = Bank();
        foreach (
            var invalid in new[]
            {
                options with
                {
                    MaxVoices = 0,
                },
                options with
                {
                    MaxVoices = 257,
                },
                options with
                {
                    DeviceId = 127,
                },
                options with
                {
                    MaxMessageBytes = 2,
                },
                options with
                {
                    MaxMessageBytes = 1_048_577,
                },
                options with
                {
                    Queue = new() { Capacity = 0 },
                },
                options with
                {
                    Queue = new() { MaxBytes = 0 },
                },
                options with
                {
                    Queue = new() { Capacity = 65_536 },
                    MaxMessageBytes = 1_048_576,
                },
            }
        )
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                Audio.Audio.PlayMidi(bank, sampler: invalid)
            );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => Audio.Audio.PlayMidi(bank, sampler: options));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.PlayMidi(bank, options: new() { Looping = true })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.PlayMidi(bank, options: new() { StartTime = 1 })
        );
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.PlayMidi(bank, options: new() { Placement = default(AudioPlacement) })
        );
    }

    [Fact]
    public void PlaybackAndControlsReachNativeBindingsAndRequireAnAudioWorld()
    {
        using var bank = Bank();
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.PlayMidi(bank));
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PlayMidi(bank, options: new() { Placement = AudioPlacement.At2D(Vector2.One) })
        );
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PlayMidi(bank, options: new() { Placement = AudioPlacement.At3D(Vector3.One) })
        );
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PlayMidi(bank, options: new() { Placement = AudioPlacement.Attached2D(default) })
        );
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PlayMidi(bank, options: new() { Placement = AudioPlacement.Attached3D(default) })
        );
        var voice = new AudioVoice(42);
        var message = new MidiMessage([0x90, 60, 127]);
        Assert.Throws<InvalidOperationException>(() => voice.MidiSampler);
        Assert.Throws<InvalidOperationException>(() => voice.MidiLooping = true);
        Assert.Throws<InvalidOperationException>(() => voice.GetMidiSamplerMonitor());
        Assert.Throws<InvalidOperationException>(() => voice.SendMidi(message, 0));
        Assert.Throws<InvalidOperationException>(() => voice.SendMidi(message, new AudioScheduledTime.DspSample(0)));
        Assert.Throws<InvalidOperationException>(() => voice.ClearMidiMessages());
        Assert.Throws<InvalidOperationException>(() => voice.SeekMidi(0));
        Assert.Throws<ArgumentNullException>(() => voice.SendMidi(null!, 0));
    }

    [Fact]
    public void PlaybackRejectsDisposedBankOrTimelineBeforeEnteringNativePlayback()
    {
        using var bank = Bank();
        byte[] bytes = [.. "MThd"u8, 0, 0, 0, 6, 0, 0, 0, 1, 0, 96, .. "MTrk"u8, 0, 0, 0, 4, 96, 0xff, 0x2f, 0];
        using var memory = AudioMemory.Create();
        using var file = MidiFile.Parse(memory, bytes);
        using var timeline = file.CreateTimeline(0, 48_000);
        timeline.Dispose();
        Assert.Throws<ObjectDisposedException>(() => Audio.Audio.PlayMidi(bank, timeline));
        bank.Dispose();
        Assert.Throws<ObjectDisposedException>(() => Audio.Audio.PlayMidi(bank));
        Assert.Throws<ArgumentNullException>(() => Audio.Audio.PlayMidi(null!));
    }
}
