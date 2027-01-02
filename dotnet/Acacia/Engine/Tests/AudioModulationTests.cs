using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioModulationTests
{
    [Fact]
    public void BusModulationValidatesSlotsAndUsesTheCommonLifetimeControls()
    {
        var bus = new AudioBus(AudioBusId.Master);
        foreach (int slot in new[] { -1, 8, int.MaxValue })
        {
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => bus.SetModulator(slot, null));
            Assert.Equal(
                "invalid audio parameter modulator slot: must be in 0..8",
                AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => bus.GetModulator(slot)).Message
            );
        }
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            bus.SetModulator(0, new AudioModulator.Random(1, 0))
        );
        Assert.Throws<InvalidOperationException>(() => bus.SetModulator(0, null));
        Assert.Throws<InvalidOperationException>(() => bus.GetModulator(0));
        var handle = AudioModulation
            .FromNative(
                new FfiAudioModulatorHandle
                {
                    Id = 1,
                    Owner = 0,
                    Kind = 2,
                    Slot = 0,
                }
            )!
            .Value;
        Assert.Equal(AudioModulatorOwner.Bus, handle.Owner);
        Assert.Equal(AudioBusId.Master, handle.Bus);
        Assert.Null(handle.Voice);
        Assert.Throws<InvalidOperationException>(() => handle.Definition);
        Assert.Throws<InvalidOperationException>(() => handle.Restart());
        Assert.Throws<InvalidOperationException>(() => handle.Release());
    }

    [Fact]
    public void InstallationHandlesRetainIdentityAndRejectDefaultBeforeNativeCalls()
    {
        Assert.Null(AudioModulation.FromNative(default));
        Assert.Throws<InvalidOperationException>(() => default(AudioModulation).Definition);
        Assert.Throws<InvalidOperationException>(() => default(AudioModulation).Restart());
        Assert.Throws<InvalidOperationException>(() => default(AudioModulation).Release());
        var first = AudioModulation
            .FromNative(
                new FfiAudioModulatorHandle
                {
                    Id = 1,
                    Owner = 42,
                    Kind = 1,
                    Slot = 7,
                }
            )!
            .Value;
        var same = AudioModulation
            .FromNative(
                new FfiAudioModulatorHandle
                {
                    Id = 1,
                    Owner = 42,
                    Kind = 1,
                    Slot = 7,
                }
            )!
            .Value;
        var replacement = AudioModulation
            .FromNative(
                new FfiAudioModulatorHandle
                {
                    Id = 2,
                    Owner = 42,
                    Kind = 1,
                    Slot = 7,
                }
            )!
            .Value;
        Assert.Equal(AudioModulatorOwner.Event, first.Owner);
        Assert.Null(first.Voice);
        Assert.Null(first.Bus);
        Assert.Equal(7, first.Slot);
        Assert.Equal(first, same);
        Assert.Equal(first.GetHashCode(), same.GetHashCode());
        Assert.NotEqual(first, replacement);
        Assert.Throws<InvalidOperationException>(() => first.Definition);
        Assert.Throws<InvalidOperationException>(() => first.Restart());
        Assert.Throws<InvalidOperationException>(() => first.Release());
        Assert.Equal(16, Marshal.SizeOf<FfiAudioModulatorHandle>());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioModulatorHandle>(nameof(FfiAudioModulatorHandle.Owner)).ToInt32());
        Assert.Equal(13, Marshal.OffsetOf<FfiAudioModulatorHandle>(nameof(FfiAudioModulatorHandle.Slot)).ToInt32());
    }

    [Fact]
    public void EventEffectControlsValidateArgumentsAndOwnership()
    {
        var instance = new AudioEventInstance(42);
        foreach (int slot in new[] { -1, 8, int.MaxValue })
        {
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => instance.GetEffectKind(slot));
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                instance.GetEffectParameter(slot, AudioGainParam.GainDb)
            );
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                instance.SetEffectParameter(slot, AudioGainParam.GainDb, 0)
            );
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => instance.GetEffectBypass(slot));
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => instance.SetEffectBypass(slot, false));
        }
        Assert.Throws<InvalidOperationException>(() => instance.GetEffectParameter(0, default));
        Assert.Throws<InvalidOperationException>(() => instance.SetEffectParameter(0, default, 0));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            instance.SetEffectParameter(0, AudioGainParam.GainDb, float.NaN)
        );
        Assert.Throws<InvalidOperationException>(() => instance.EffectCount);
        Assert.Throws<InvalidOperationException>(() => instance.GetEffectKind(0));
        Assert.Throws<InvalidOperationException>(() => instance.GetEffectParameter(0, AudioGainParam.GainDb));
        Assert.Throws<InvalidOperationException>(() => instance.SetEffectParameter(0, AudioGainParam.GainDb, 0));
        Assert.Throws<InvalidOperationException>(() => instance.GetEffectBypass(0));
        Assert.Throws<InvalidOperationException>(() => instance.SetEffectBypass(0, false));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.EffectCount);
        Assert.Throws<ObjectDisposedException>(() => instance.GetEffectKind(0));
        Assert.Throws<ObjectDisposedException>(() => instance.GetEffectParameter(0, AudioGainParam.GainDb));
        Assert.Throws<ObjectDisposedException>(() => instance.SetEffectParameter(0, AudioGainParam.GainDb, 0));
        Assert.Throws<ObjectDisposedException>(() => instance.GetEffectBypass(0));
        Assert.Throws<ObjectDisposedException>(() => instance.SetEffectBypass(0, false));
    }

    [Fact]
    public void EventSendsValidateOwnershipBeforeNativeCalls()
    {
        var instance = new AudioEventInstance(42);
        AudioBus bus = new(new AudioBusId(9));
        Assert.Throws<InvalidOperationException>(() => instance.GetSendLevel(bus));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.GetSendLevel(bus));
    }

    [Fact]
    public void EventModulationValidatesSlotsAndOwnershipBeforeNativeCalls()
    {
        var instance = new AudioEventInstance(42);
        foreach (int slot in new[] { -1, 8, int.MaxValue })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => instance.GetModulator(slot));
        Assert.Throws<InvalidOperationException>(() => instance.GetModulator(0));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.GetModulator(0));
    }

    [Fact]
    public void ModulatorKindsRoundtripWithoutLosingSeedsOrEnvelopeTimes()
    {
        AudioModulator[] values =
        [
            new AudioModulator.Sidechain(new AudioBusId(42), -50, 6, 0.01f, 0.2f, 0.1f, 0.9f, true),
            new AudioModulator.Lfo(AudioLfoWaveform.Sine, 2, -1, 1)
            {
                Target = new AudioModulationTarget.EffectParameter(7, AudioGainParam.GainDb, -12),
            },
            new AudioModulator.Lfo(AudioLfoWaveform.Triangle, 2, 0.25f, 0.75f, 0.5f)
            {
                Target = new AudioModulationTarget.PlaybackRate(),
            },
            new AudioModulator.Random(0.1f, 0.9f)
            {
                Target = new AudioModulationTarget.SendLevel(new AudioBusId(42), AudioSendTap.PreFader),
            },
            new AudioModulator.Random(0.1f, 0.9f) { Target = new AudioModulationTarget.SendLevel(new AudioBusId(42)) },
            new AudioModulator.Ahdsr(0.01f, 0.02f, 0.03f, 0.5f, 0.04f),
            new AudioModulator.Random(0.5f, 2f, 3, 0x123456789abcdef0),
        ];
        foreach (AudioModulator value in values)
            Assert.Equal(value, AudioModulator.FromNative(value.ToNative()));
        Assert.Null(AudioModulator.FromNative(default));
        Assert.Throws<InvalidOperationException>(() =>
            AudioModulator.FromNative(new FfiAudioModulator { Kind = 3, Target = 255 })
        );
        Assert.Throws<InvalidOperationException>(() =>
            AudioModulator.FromNative(
                new FfiAudioModulator
                {
                    Kind = 3,
                    Target = 2,
                    TargetPreFader = 2,
                }
            )
        );
        Assert.Equal(80, Marshal.SizeOf<FfiAudioModulator>());
        Assert.Equal(12, Marshal.OffsetOf<FfiAudioModulator>(nameof(FfiAudioModulator.Min)).ToInt32());
        Assert.Equal(44, Marshal.OffsetOf<FfiAudioModulator>(nameof(FfiAudioModulator.Release)).ToInt32());
        Assert.Equal(52, Marshal.OffsetOf<FfiAudioModulator>(nameof(FfiAudioModulator.TargetSlot)).ToInt32());
        Assert.Equal(60, Marshal.OffsetOf<FfiAudioModulator>(nameof(FfiAudioModulator.Amount)).ToInt32());
        Assert.Equal(64, Marshal.OffsetOf<FfiAudioModulator>(nameof(FfiAudioModulator.SourceBus)).ToInt32());
        Assert.Throws<InvalidOperationException>(() =>
            AudioModulator.FromNative(new FfiAudioModulator { Kind = 4, SourceInverted = 2 })
        );
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.ModulationLatencyFrames);
    }

    [Fact]
    public void EachTargetCarriesItselfToNativeAndBack()
    {
        foreach (
            (AudioModulationTarget target, byte native) in new (AudioModulationTarget, byte)[]
            {
                (new AudioModulationTarget.Volume(), 0),
                (new AudioModulationTarget.PlaybackRate(), 1),
                (new AudioModulationTarget.SendLevel(new AudioBusId(9)), 2),
                (new AudioModulationTarget.EffectParameter(0, AudioGainParam.GainDb, 1), 3),
                (new AudioModulationTarget.Pan(), 4),
                (new AudioModulationTarget.Transposition(1), 5),
            }
        )
        {
            FfiAudioModulator value = new AudioModulator.Random(0, 1) { Target = target }.ToNative();
            Assert.Equal(native, value.Target);
            Assert.Equal(target, AudioModulator.FromNative(value)!.Target);
        }
        Assert.Equal(new AudioModulationTarget.Volume(), new AudioModulator.Random(0, 1).Target);
    }

    [Fact]
    public void EffectModulationRejectsInvalidTargetsAndBipolarMultipliers()
    {
        static FfiAudioModulator Native(int slot, AudioEffectParameterId parameter, float amount) =>
            new AudioModulator.Random(0, 1)
            {
                Target = new AudioModulationTarget.EffectParameter(slot, parameter, amount),
            }.ToNative();

        foreach (int slot in new[] { -1, 8, int.MaxValue })
            Assert.Equal(
                "invalid audio parameter effect modulator: requires slot 0..8, finite amount and a parameter the "
                    + "effect has; latency-changing lookahead is not modulatable",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() => Native(slot, AudioGainParam.GainDb, 1))
                    .Message
            );
        Assert.Throws<InvalidOperationException>(() => Native(0, default, 1));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => Native(0, AudioLimiterParam.LookaheadMs, 1));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Native(0, AudioMultibandDynamicsParam.LookaheadMs, 1)
        );
        foreach (float amount in new[] { float.NaN, float.PositiveInfinity })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => Native(0, AudioGainParam.GainDb, amount));
        foreach (
            AudioModulationTarget target in new AudioModulationTarget[]
            {
                new AudioModulationTarget.Volume(),
                new AudioModulationTarget.PlaybackRate(),
                new AudioModulationTarget.SendLevel(new AudioBusId(9)),
            }
        )
            Assert.Equal(
                "invalid audio parameter modulator: volume, playback_rate and send replacement values or "
                    + "multipliers must be non-negative",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() =>
                        new AudioModulator.Random(-1, 1) { Target = target }.ToNative()
                    )
                    .Message
            );
    }

    [Fact]
    public void CustomEffectTargetsKeepTheirParameter()
    {
        AudioEffectParameterId last = AudioEffectParameterId.At(AudioEffectKind.Custom, 63);
        AudioModulator definition = new AudioModulator.Lfo(AudioLfoWaveform.Saw, 2, -1, 1)
        {
            Target = new AudioModulationTarget.EffectParameter(7, last, 0.5f),
            Combination = AudioModulationCombination.Add,
        };
        var native = definition.ToNative();
        Assert.Equal(last.Code, native.TargetParameter);
        Assert.Equal(definition, AudioModulator.FromNative(native));
        Assert.Throws<InvalidOperationException>(() => new AudioBus(AudioBusId.Master).SetModulator(0, definition));
    }

    [Fact]
    public void InvalidModulatorsAndSlotsFailBeforeCallingNativeCode()
    {
        AudioModulator[] invalid =
        [
            new AudioModulator.Sidechain(new AudioBusId(42), 0, 0),
            new AudioModulator.Sidechain(new AudioBusId(42), -121, 0),
            new AudioModulator.Sidechain(new AudioBusId(42), -20, 25),
            new AudioModulator.Sidechain(new AudioBusId(42), AttackSeconds: -1),
            new AudioModulator.Sidechain(new AudioBusId(42), ReleaseSeconds: float.NaN),
            new AudioModulator.Lfo(AudioLfoWaveform.Sine, 0),
            new AudioModulator.Lfo(AudioLfoWaveform.Sine, 1001),
            new AudioModulator.Lfo(AudioLfoWaveform.Sine, 1, Phase: 1),
            new AudioModulator.Lfo(AudioLfoWaveform.Sine, 1, Phase: float.NaN),
            new AudioModulator.Ahdsr(-1, 0, 0, 1, 0),
            new AudioModulator.Ahdsr(0, 0, 0, 2, 0),
            new AudioModulator.Ahdsr(0, 0, 0, 1, float.PositiveInfinity),
            new AudioModulator.Random(2, 1),
            new AudioModulator.Random(0, 17),
            new AudioModulator.Random(0, 1, float.NaN),
        ];
        foreach (AudioModulator value in invalid)
            Assert.Equal(
                "invalid audio parameter modulator: invalid modulation bounds, frequency, phase or envelope "
                    + "duration/level",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() => new AudioBus(AudioBusId.Master).SetModulator(0, value))
                    .Message
            );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioBus(AudioBusId.Master).SetModulator(0, new AudioModulator.Lfo((AudioLfoWaveform)4, 1))
        );
        foreach (int slot in new[] { -1, 8, int.MaxValue })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => default(AudioVoice).GetModulator(slot));
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(42).GetModulator(0));
    }

    [Fact]
    public void CombinationsRoundTripAndValidateSignedAddition()
    {
        foreach (var combination in Enum.GetValues<AudioModulationCombination>())
        {
            AudioModulator modulator = new AudioModulator.Random(0.25f, 0.75f) { Combination = combination };
            var native = modulator.ToNative();
            Assert.Equal((byte)combination, native.Combination);
            Assert.Equal(modulator, AudioModulator.FromNative(native));
            AudioModulator signed = new AudioModulator.Random(-0.5f, 0.5f) { Combination = combination };
            if (combination == AudioModulationCombination.Add)
                Assert.Equal(-0.5f, signed.ToNative().Min);
            else
                AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => signed.ToNative());
        }
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioModulator.Random(0, 1) { Combination = (AudioModulationCombination)3 }.ToNative()
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioModulator.FromNative(new FfiAudioModulator { Kind = 3, Combination = 3 })
        );
    }

    [Fact]
    public void PanModulatorsPreserveSignedRangesForEveryCombination()
    {
        foreach (var combination in Enum.GetValues<AudioModulationCombination>())
        {
            AudioModulator modulator = new AudioModulator.Lfo(AudioLfoWaveform.Saw, 2, -1, 1)
            {
                Target = new AudioModulationTarget.Pan(),
                Combination = combination,
            };
            var native = modulator.ToNative();
            Assert.Equal((byte)4, native.Target);
            Assert.Equal(-1f, native.Min);
            Assert.Equal(1f, native.Max);
            Assert.Equal(modulator, AudioModulator.FromNative(native));
        }
    }

    [Fact]
    public void TranspositionModulatorsPreserveSemitoneScaleAndSignedRanges()
    {
        foreach (var combination in Enum.GetValues<AudioModulationCombination>())
        {
            AudioModulator modulator = new AudioModulator.Lfo(AudioLfoWaveform.Sine, 5, -1, 1)
            {
                Target = new AudioModulationTarget.Transposition(-24),
                Combination = combination,
            };
            var native = modulator.ToNative();
            Assert.Equal((byte)5, native.Target);
            Assert.Equal(-24f, native.Amount);
            Assert.Equal(-1f, native.Min);
            Assert.Equal(1f, native.Max);
            Assert.Equal(modulator, AudioModulator.FromNative(native));
        }
        foreach (float amount in new[] { float.NaN, float.PositiveInfinity, float.NegativeInfinity })
            Assert.Equal(
                "invalid audio parameter transposition modulator: amount must be finite",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() =>
                        new AudioModulator.Random(0, 1)
                        {
                            Target = new AudioModulationTarget.Transposition(amount),
                        }.ToNative()
                    )
                    .Message
            );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioModulator.FromNative(
                new FfiAudioModulator
                {
                    Kind = 3,
                    Target = 5,
                    Amount = float.NaN,
                }
            )
        );
    }
}
