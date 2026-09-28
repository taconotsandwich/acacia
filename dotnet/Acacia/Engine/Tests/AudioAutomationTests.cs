using Xunit;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

public class AudioAutomationTests
{
    [Fact]
    public void AutomationPointsCarrySignedValuesAndFullClockPrecision()
    {
        var point = new AudioAutomationPoint(ulong.MaxValue - 1, -24, FadeShape.SCurve).ToNative();
        Assert.Equal(ulong.MaxValue - 1, point.DspSample);
        Assert.Equal(-24, point.Value);
        Assert.Equal((byte)FadeShape.SCurve, point.Shape);
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioAutomationPoint(0, float.NaN).ToNative());
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioAutomationPoint(0, float.PositiveInfinity).ToNative());
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioAutomationPoint(0, -1, (FadeShape)255).ToNative());
    }

    [Fact]
    public void InvalidCurvesFailBeforeNativeCalls()
    {
        var voice = AudioAutomationTarget.VoiceGain(new AudioVoice(42));
        var bus = AudioAutomationTarget.BusGain(AudioMixer.MasterBus);
        var pan = AudioAutomationTarget.VoicePan(new AudioVoice(42));
        var handle = new AudioAutomation(voice, 1);
        foreach (float volume in new[] { -1f, float.NaN, float.PositiveInfinity })
        {
            var point = new AudioAutomationPoint(0, volume);
            Assert.Throws<ArgumentOutOfRangeException>(() => handle.AddPoint(point));
            Assert.Throws<ArgumentOutOfRangeException>(() => Audio.ScheduleAutomation(bus, new[] { point }));
        }
        Assert.Equal(-1, pan.Resolve(new AudioAutomationPoint(0, -1)).Value);
        foreach (float value in new[] { -1.1f, 1.1f, float.NaN })
            Assert.Throws<ArgumentOutOfRangeException>(() => Audio.ScheduleAutomation(pan, new[] { new AudioAutomationPoint(0, value) }));
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.AddPoint(new AudioAutomationPoint(0, 1, (FadeShape)9)));
        Assert.Throws<ArgumentException>(() => Audio.ScheduleAutomation(voice, new[] { new AudioAutomationPoint(20, 1), new AudioAutomationPoint(20, 0) }));
        Assert.Throws<ArgumentException>(() => handle.ReplacePoints(new[] { new AudioAutomationPoint(20, 1), new AudioAutomationPoint(10, 0) }));
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.ReplacePoints(new AudioAutomationPoint[4097]));
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.RemovePoints(5, 4));
    }

    [Fact]
    public void CurveOperationsRequireAnActiveWorld()
    {
        foreach (var target in new[] { AudioAutomationTarget.VoiceGain(new AudioVoice(42)), AudioAutomationTarget.VoicePan(new AudioVoice(42)), AudioAutomationTarget.BusGain(AudioMixer.MasterBus), AudioAutomationTarget.VoiceSend(new AudioVoice(42), AudioMixer.MasterBus), AudioAutomationTarget.BusSend(new AudioBus(new AudioBusId(11)), AudioMixer.MasterBus, true) })
        {
            var handle = new AudioAutomation(target, 1);
            Assert.Equal(target, handle.Target);
            Assert.Throws<InvalidOperationException>(() => handle.Points);
            Assert.Throws<InvalidOperationException>(() => Audio.ScheduleAutomation(target, new[] { new AudioAutomationPoint(1ul << 40, 0.5f) }));
            Assert.Throws<InvalidOperationException>(() => handle.ReplacePoints(Array.Empty<AudioAutomationPoint>()));
            Assert.Throws<InvalidOperationException>(() => handle.AddPoint(new AudioAutomationPoint(10, 1)));
            Assert.Throws<InvalidOperationException>(() => handle.RemovePoints(0, ulong.MaxValue));
            Assert.Throws<InvalidOperationException>(() => handle.Cancel());
        }
        Assert.Throws<InvalidOperationException>(() => default(AudioAutomation).Cancel());
    }
    [Fact]
    public void SendTargetsPreserveRoutingAndNativeLayout()
    {
        Assert.Equal(12, Marshal.SizeOf<FfiAudioAutomationTarget>());
        Assert.Equal(4, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Destination)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Kind)).ToInt32());
        Assert.Equal(9, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Tap)).ToInt32());
        var destination = new AudioBus(new AudioBusId(29));
        foreach (bool preFader in new[] { false, true })
        {
            foreach (var target in new[] { AudioAutomationTarget.VoiceSend(new AudioVoice(42), destination, preFader), AudioAutomationTarget.BusSend(new AudioBus(new AudioBusId(42)), destination, preFader) })
            {
                var native = target.ToNative();
                Assert.Equal(42u, native.Owner);
                Assert.Equal(29u, native.Destination);
                Assert.Equal((byte)target.Kind, native.Kind);
                Assert.Equal(preFader ? (byte)1 : (byte)0, native.Tap);
                Assert.Throws<ArgumentOutOfRangeException>(() => Audio.ScheduleAutomation(target, new[] { new AudioAutomationPoint(0, -1) }));
            }
        }
        Assert.Throws<ArgumentNullException>(() => AudioAutomationTarget.VoiceSend(new AudioVoice(1), null!));
        Assert.Throws<ArgumentNullException>(() => AudioAutomationTarget.BusSend(null!, destination));
    }

}
