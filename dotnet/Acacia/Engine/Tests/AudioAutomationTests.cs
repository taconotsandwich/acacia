using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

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
        Assert.Equal(
            "invalid audio parameter automation points: automation value must be finite",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () => new AudioAutomationPoint(0, float.NaN).ToNative())
                .Message
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            new AudioAutomationPoint(0, float.PositiveInfinity).ToNative()
        );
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
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => handle.AddPoint(point));
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                Audio.Audio.ScheduleAutomation(bus, new[] { point })
            );
        }
        Assert.Equal(
            "invalid audio parameter automation points: automation value is outside the target range",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () => handle.AddPoint(new AudioAutomationPoint(0, -1)))
                .Message
        );
        Assert.Equal(-1, pan.Resolve(new AudioAutomationPoint(0, -1)).Value);
        foreach (float value in new[] { -1.1f, 1.1f, float.NaN })
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                Audio.Audio.ScheduleAutomation(pan, new[] { new AudioAutomationPoint(0, value) })
            );
        Assert.Throws<ArgumentOutOfRangeException>(() => handle.AddPoint(new AudioAutomationPoint(0, 1, (FadeShape)9)));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.ScheduleAutomation(
                voice,
                new[] { new AudioAutomationPoint(20, 1), new AudioAutomationPoint(20, 0) }
            )
        );
        Assert.Equal(
            "invalid audio parameter automation points: automation points must have strictly increasing samples",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    handle.ReplacePoints(new[] { new AudioAutomationPoint(20, -1), new AudioAutomationPoint(10, 0) })
                )
                .Message
        );
        Assert.Equal(
            "invalid audio parameter automation points: too many automation points",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () => handle.ReplacePoints(new AudioAutomationPoint[4097]))
                .Message
        );
        Assert.Equal(
            "invalid audio parameter automation points: automation range must be ordered",
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => handle.RemovePoints(5, 4)).Message
        );
    }

    [Fact]
    public void CurveOperationsRequireAnActiveWorld()
    {
        foreach (
            var target in new[]
            {
                AudioAutomationTarget.VoiceGain(new AudioVoice(42)),
                AudioAutomationTarget.VoicePan(new AudioVoice(42)),
                AudioAutomationTarget.VoiceTransposition(new AudioVoice(42)),
                AudioAutomationTarget.BusGain(AudioMixer.MasterBus),
                AudioAutomationTarget.VoiceSend(new AudioVoice(42), AudioMixer.MasterBus),
                AudioAutomationTarget.BusSend(
                    new AudioBus(new AudioBusId(11)),
                    AudioMixer.MasterBus,
                    AudioSendTap.PreFader
                ),
                AudioAutomationTarget.EffectParameter(Effect(0), 13),
                AudioAutomationTarget.EffectParameter(Effect(1), 13),
            }
        )
        {
            var handle = new AudioAutomation(target, 1);
            Assert.Equal(target, handle.Target);
            Assert.Throws<InvalidOperationException>(() => handle.Points);
            Assert.Throws<InvalidOperationException>(() =>
                Audio.Audio.ScheduleAutomation(target, new[] { new AudioAutomationPoint(1ul << 40, 0.5f) })
            );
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
        Assert.Equal(32, Marshal.SizeOf<FfiAudioAutomationTarget>());
        Assert.Equal(
            0,
            Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Generation)).ToInt32()
        );
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Owner)).ToInt32());
        Assert.Equal(
            12,
            Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Destination)).ToInt32()
        );
        Assert.Equal(16, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Slot)).ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Index)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Kind)).ToInt32());
        Assert.Equal(25, Marshal.OffsetOf<FfiAudioAutomationTarget>(nameof(FfiAudioAutomationTarget.Tap)).ToInt32());
        var destination = new AudioBus(new AudioBusId(29));
        foreach (AudioSendTap tap in new[] { AudioSendTap.PostFader, AudioSendTap.PreFader })
        {
            foreach (
                var target in new[]
                {
                    AudioAutomationTarget.VoiceSend(new AudioVoice(42), destination, tap),
                    AudioAutomationTarget.BusSend(new AudioBus(new AudioBusId(42)), destination, tap),
                }
            )
            {
                var native = target.ToNative();
                Assert.Equal(tap, target.Tap);
                Assert.Equal(42u, native.Owner);
                Assert.Equal(29u, native.Destination);
                Assert.Equal((byte)target.Kind, native.Kind);
                Assert.Equal(tap == AudioSendTap.PreFader ? (byte)1 : (byte)0, native.Tap);
                AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                    Audio.Audio.ScheduleAutomation(target, new[] { new AudioAutomationPoint(0, -1) })
                );
            }
        }
        Assert.Throws<ArgumentNullException>(() => AudioAutomationTarget.VoiceSend(new AudioVoice(1), null!));
        Assert.Throws<ArgumentNullException>(() => AudioAutomationTarget.BusSend(null!, destination));
    }

    [Theory]
    [InlineData((byte)0, AudioAutomationTargetKind.BusEffectParameter)]
    [InlineData((byte)1, AudioAutomationTargetKind.VoiceEffectParameter)]
    public void EffectTargetsPreserveIdentityAndAcceptSignedFloatValues(byte ownerKind, AudioAutomationTargetKind kind)
    {
        var target = AudioAutomationTarget.EffectParameter(Effect(ownerKind), 13);
        var native = target.ToNative();
        Assert.Equal(kind, target.Kind);
        Assert.Equal((byte)kind, native.Kind);
        Assert.Equal(1ul << 40, native.Generation);
        Assert.Equal(42u, native.Owner);
        Assert.Equal(3u, native.Slot);
        Assert.Equal(13u, native.Index);
        Assert.Equal(0u, native.Destination);
        Assert.Equal((byte)0, native.Tap);
        Assert.Equal(-24, target.Resolve(new AudioAutomationPoint(0, -24)).Value);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            target.Resolve(new AudioAutomationPoint(0, float.NaN))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioAutomationTarget.EffectParameter(Effect(ownerKind), -1));
        Assert.Equal(
            "invalid audio parameter automation: requires a float effect parameter",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    AudioAutomationTarget.EffectParameter(Effect(ownerKind), 64)
                )
                .Message
        );
        Assert.Throws<InvalidOperationException>(() => AudioAutomationTarget.EffectParameter(default, 0));
    }

    private static AudioEffect Effect(byte kind) =>
        new(
            new FfiAudioEffectHandle
            {
                Generation = 1ul << 40,
                TargetId = 42,
                Slot = 3,
                TargetKind = kind,
            }
        );

    [Fact]
    public void TranspositionTargetsPreserveVoiceAndValidateSemitoneRange()
    {
        var target = AudioAutomationTarget.VoiceTransposition(new AudioVoice(42));
        var native = target.ToNative();
        Assert.Equal(AudioAutomationTargetKind.VoiceTransposition, target.Kind);
        Assert.Equal((byte)7, native.Kind);
        Assert.Equal(42u, native.Owner);
        Assert.Equal(0ul, native.Generation);
        Assert.Equal(0u, native.Slot);
        Assert.Equal(0u, native.Index);
        Assert.Equal(0u, native.Destination);
        Assert.Equal((byte)0, native.Tap);
        foreach (float value in new[] { -24f, -12f, 0f, 12f, 24f })
            Assert.Equal(value, target.Resolve(new AudioAutomationPoint(1ul << 42, value)).Value);
        foreach (float value in new[] { -24.1f, 24.1f, float.NaN, float.PositiveInfinity })
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                Audio.Audio.ScheduleAutomation(target, new[] { new AudioAutomationPoint(0, value) })
            );
    }
}
