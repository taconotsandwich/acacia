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
            Assert.Throws<ArgumentOutOfRangeException>(() => bus.SetModulator(slot, null));
            Assert.Throws<ArgumentOutOfRangeException>(() => bus.GetModulator(slot));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => bus.SetModulator(0, new AudioRandomModulator(1, 0)));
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
        Assert.Equal(0u, handle.OwnerId);
        Assert.Throws<InvalidOperationException>(() => handle.Definition);
        Assert.Throws<InvalidOperationException>(() => handle.Remove());
        Assert.Throws<InvalidOperationException>(() => handle.Restart());
        Assert.Throws<InvalidOperationException>(() => handle.Release());
    }

    [Fact]
    public void InstallationHandlesRetainIdentityAndRejectDefaultBeforeNativeCalls()
    {
        Assert.Null(AudioModulation.FromNative(default));
        Assert.Throws<InvalidOperationException>(() => default(AudioModulation).Definition);
        Assert.Throws<InvalidOperationException>(() => default(AudioModulation).Remove());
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
        Assert.Equal(42u, first.OwnerId);
        Assert.Equal(7, first.Slot);
        Assert.Equal(first, same);
        Assert.Equal(first.GetHashCode(), same.GetHashCode());
        Assert.NotEqual(first, replacement);
        Assert.Throws<InvalidOperationException>(() => first.Definition);
        Assert.Throws<InvalidOperationException>(() => first.Remove());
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
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.GetEffectKind(slot));
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.GetEffectParameter(slot, 0));
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetEffectParameter(slot, 0, 0));
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.GetEffectBypass(slot));
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetEffectBypass(slot, false));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.GetEffectParameter(0, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetEffectParameter(0, -1, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetEffectParameter(0, 0, float.NaN));
        Assert.Throws<InvalidOperationException>(() => instance.EffectCount);
        Assert.Throws<InvalidOperationException>(() => instance.GetEffectKind(0));
        Assert.Throws<InvalidOperationException>(() => instance.GetEffectParameter(0, 0));
        Assert.Throws<InvalidOperationException>(() => instance.SetEffectParameter(0, 0, 0));
        Assert.Throws<InvalidOperationException>(() => instance.GetEffectBypass(0));
        Assert.Throws<InvalidOperationException>(() => instance.SetEffectBypass(0, false));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.EffectCount);
        Assert.Throws<ObjectDisposedException>(() => instance.GetEffectKind(0));
        Assert.Throws<ObjectDisposedException>(() => instance.GetEffectParameter(0, 0));
        Assert.Throws<ObjectDisposedException>(() => instance.SetEffectParameter(0, 0, 0));
        Assert.Throws<ObjectDisposedException>(() => instance.GetEffectBypass(0));
        Assert.Throws<ObjectDisposedException>(() => instance.SetEffectBypass(0, false));
    }

    [Fact]
    public void EventSendsValidateLevelsAndOwnershipBeforeNativeCalls()
    {
        var instance = new AudioEventInstance(42);
        AudioBusId bus = new(9);
        foreach (float value in new[] { -1f, float.NaN, float.PositiveInfinity })
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetSend(bus, value));
        Assert.Throws<InvalidOperationException>(() => instance.SetSend(bus, 0.5f));
        Assert.Throws<InvalidOperationException>(() => instance.GetSendLevel(bus));
        Assert.Throws<InvalidOperationException>(() => instance.RemoveSend(bus));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.SetSend(bus, 0.5f));
        Assert.Throws<ObjectDisposedException>(() => instance.GetSendLevel(bus));
        Assert.Throws<ObjectDisposedException>(() => instance.RemoveSend(bus));
    }

    [Fact]
    public void EventModulationValidatesSlotsValuesAndOwnershipBeforeNativeCalls()
    {
        var instance = new AudioEventInstance(42);
        foreach (int slot in new[] { -1, 8, int.MaxValue })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetModulator(slot, null));
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.GetModulator(slot));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetModulator(0, new AudioRandomModulator(1, 0)));
        Assert.Throws<InvalidOperationException>(() => instance.SetModulator(0, null));
        Assert.Throws<InvalidOperationException>(() => instance.GetModulator(0));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.SetModulator(0, null));
        Assert.Throws<ObjectDisposedException>(() => instance.GetModulator(0));
    }

    [Fact]
    public void ModulatorKindsRoundtripWithoutLosingSeedsOrEnvelopeTimes()
    {
        AudioModulator[] values =
        [
            new AudioSidechainModulator(new AudioBusId(42), -50, 6, 0.01f, 0.2f, 0.1f, 0.9f, true),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 2, -1, 1)
            {
                Target = AudioModulationTarget.EffectParameter(7, AudioEffectKind.Gain, 0, -12),
            },
            new AudioLfoModulator(AudioLfoWaveform.Triangle, 2, 0.25f, 0.75f, 0.5f)
            {
                Target = AudioModulationTarget.PlaybackRate,
            },
            new AudioRandomModulator(0.1f, 0.9f) { Target = AudioModulationTarget.SendLevel(new AudioBusId(42), true) },
            new AudioRandomModulator(0.1f, 0.9f) { Target = AudioModulationTarget.SendLevel(new AudioBusId(42)) },
            new AudioAhdsrModulator(0.01f, 0.02f, 0.03f, 0.5f, 0.04f),
            new AudioRandomModulator(0.5f, 2f, 3, 0x123456789abcdef0),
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
        Assert.Equal(56, Marshal.OffsetOf<FfiAudioModulator>(nameof(FfiAudioModulator.Amount)).ToInt32());
        Assert.Equal(60, Marshal.OffsetOf<FfiAudioModulator>(nameof(FfiAudioModulator.SourceBus)).ToInt32());
        Assert.Throws<InvalidOperationException>(() =>
            AudioModulator.FromNative(new FfiAudioModulator { Kind = 4, SourceInverted = 2 })
        );
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.ModulationLatencyFrames);
    }

    [Fact]
    public void EffectModulationRejectsInvalidTargetsAndBipolarMultipliers()
    {
        foreach (int slot in new[] { -1, 8, int.MaxValue })
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                AudioModulationTarget.EffectParameter(slot, AudioEffectKind.Gain, 0, 1)
            );
        foreach (AudioEffectKind kind in new[] { (AudioEffectKind)255 })
            Assert.Throws<ArgumentOutOfRangeException>(() => AudioModulationTarget.EffectParameter(0, kind, 0, 1));
        foreach (int parameter in new[] { -1, 65536 })
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                AudioModulationTarget.EffectParameter(0, AudioEffectKind.Gain, parameter, 1)
            );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioModulationTarget.EffectParameter(0, AudioEffectKind.Limiter, 1, 1)
        );
        foreach (float amount in new[] { float.NaN, float.PositiveInfinity })
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                AudioModulationTarget.EffectParameter(0, AudioEffectKind.Gain, 0, amount)
            );
        foreach (
            AudioModulationTarget target in new[]
            {
                AudioModulationTarget.Volume,
                AudioModulationTarget.PlaybackRate,
                AudioModulationTarget.SendLevel(new AudioBusId(9)),
            }
        )
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                new AudioRandomModulator(-1, 1) { Target = target }.ToNative()
            );
    }

    [Fact]
    public void CustomEffectTargetsPreserveDynamicFloatParameterIndices()
    {
        AudioModulator definition = new AudioLfoModulator(AudioLfoWaveform.Saw, 2, -1, 1)
        {
            Target = AudioModulationTarget.EffectParameter(7, AudioEffectKind.Custom, 63, 0.5f),
            Combination = AudioModulationCombination.Add,
        };
        var native = definition.ToNative();
        Assert.Equal((byte)AudioEffectKind.Custom, native.TargetEffect);
        Assert.Equal((ushort)63, native.TargetParameter);
        Assert.Equal(definition, AudioModulator.FromNative(native));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioModulationTarget.EffectParameter(0, AudioEffectKind.Custom, 64, 1)
        );
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(42).SetModulator(0, definition));
        Assert.Throws<InvalidOperationException>(() => new AudioBus(AudioBusId.Master).SetModulator(0, definition));
    }

    [Fact]
    public void InvalidModulatorsAndSlotsFailBeforeCallingNativeCode()
    {
        AudioModulator[] invalid =
        [
            new AudioSidechainModulator(new AudioBusId(42), 0, 0),
            new AudioSidechainModulator(new AudioBusId(42), -121, 0),
            new AudioSidechainModulator(new AudioBusId(42), -20, 25),
            new AudioSidechainModulator(new AudioBusId(42), Attack: -1),
            new AudioSidechainModulator(new AudioBusId(42), Release: float.NaN),
            new AudioLfoModulator((AudioLfoWaveform)4, 1),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 0),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 1001),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 1, Phase: 1),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 1, Phase: float.NaN),
            new AudioAhdsrModulator(-1, 0, 0, 1, 0),
            new AudioAhdsrModulator(0, 0, 0, 2, 0),
            new AudioAhdsrModulator(0, 0, 0, 1, float.PositiveInfinity),
            new AudioRandomModulator(2, 1),
            new AudioRandomModulator(0, 17),
            new AudioRandomModulator(0, 1, float.NaN),
        ];
        foreach (AudioModulator value in invalid)
            Assert.Throws<ArgumentOutOfRangeException>(() => default(AudioVoice).SetModulator(0, value));
        foreach (int slot in new[] { -1, 8, int.MaxValue })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => default(AudioVoice).SetModulator(slot, null));
            Assert.Throws<ArgumentOutOfRangeException>(() => default(AudioVoice).GetModulator(slot));
        }
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(42).SetModulator(0, null));
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(42).GetModulator(0));
    }

    [Fact]
    public void CombinationsRoundTripAndValidateSignedAddition()
    {
        foreach (var combination in Enum.GetValues<AudioModulationCombination>())
        {
            AudioModulator modulator = new AudioRandomModulator(0.25f, 0.75f) { Combination = combination };
            var native = modulator.ToNative();
            Assert.Equal((byte)combination, native.Combination);
            Assert.Equal(modulator, AudioModulator.FromNative(native));
            AudioModulator signed = new AudioRandomModulator(-0.5f, 0.5f) { Combination = combination };
            if (combination == AudioModulationCombination.Add)
                Assert.Equal(-0.5f, signed.ToNative().Min);
            else
                Assert.Throws<ArgumentOutOfRangeException>(() => signed.ToNative());
        }
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioRandomModulator(0, 1) { Combination = (AudioModulationCombination)3 }.ToNative()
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
            AudioModulator modulator = new AudioLfoModulator(AudioLfoWaveform.Saw, 2, -1, 1)
            {
                Target = AudioModulationTarget.Pan,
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
            AudioModulator modulator = new AudioLfoModulator(AudioLfoWaveform.Sine, 5, -1, 1)
            {
                Target = AudioModulationTarget.Transposition(-24),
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
            Assert.Throws<ArgumentOutOfRangeException>(() => AudioModulationTarget.Transposition(amount));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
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
