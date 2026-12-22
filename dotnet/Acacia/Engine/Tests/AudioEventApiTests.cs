using System.Numerics;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioEventApiTests
{
    private static readonly AudioParameter Mood = new("mood");
    private static readonly AudioParameter Intensity = new("intensity");
    private static readonly AudioTransition Chorus = new("chorus");

    [Fact]
    public void TransitionStatusReportsUnavailableAndReleasedInstances()
    {
        Assert.Equal(-1, NativeMethods.acacia_audio_event_get_transition_status(1, IntPtr.Zero));
        var instance = new AudioEventInstance(1);
        Assert.Throws<InvalidOperationException>(() => instance.Transition);
        Assert.Throws<InvalidOperationException>(() => instance.CancelTransition());
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.Transition);
        Assert.Throws<ObjectDisposedException>(() => instance.CancelTransition());
    }

    [Fact]
    public void SnapshotIntensityValidatesInputAndReportsUnavailableOrReleasedInstances()
    {
        Assert.True(float.IsNaN(NativeMethods.acacia_audio_event_get_snapshot_intensity(1)));
        Assert.NotEqual(0, (int)NativeMethods.acacia_audio_event_set_snapshot_intensity(1, 0.5f, 0.1f, 0));
        var instance = new AudioEventInstance(1);
        foreach (var intensity in new[] { float.NaN, float.PositiveInfinity, float.NegativeInfinity, -0.1f, 1.1f })
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.SnapshotIntensity = intensity);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            instance.SetSnapshotIntensity(0.5f, new AudioFade { Seconds = -1 })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            instance.SetSnapshotIntensity(0.5f, new AudioFade { Shape = (FadeShape)255 })
        );
        Assert.Throws<InvalidOperationException>(() => instance.SnapshotIntensity);
        Assert.Throws<InvalidOperationException>(() => instance.SetSnapshotIntensity(0.5f, AudioFade.SCurve(0.1f)));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.SnapshotIntensity);
        Assert.Throws<ObjectDisposedException>(() => instance.SnapshotIntensity = 0.5f);
    }

    [Fact]
    public void BusInheritanceReportsUnavailableAndReleasedInstances()
    {
        Assert.Equal(byte.MaxValue, NativeMethods.acacia_audio_event_get_inherit_bus(1));
        Assert.NotEqual(0, (int)NativeMethods.acacia_audio_event_set_inherit_bus(1, 1));
        Assert.Equal(-1, NativeMethods.acacia_audio_event_get_bus(1, IntPtr.Zero, 0));
        var instance = new AudioEventInstance(1);
        Assert.Throws<InvalidOperationException>(() => instance.InheritBus);
        Assert.Throws<InvalidOperationException>(() => instance.InheritBus = true);
        Assert.Throws<InvalidOperationException>(() => instance.Bus);
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.InheritBus);
        Assert.Throws<ObjectDisposedException>(() => instance.InheritBus = false);
        Assert.Throws<ObjectDisposedException>(() => instance.Bus);
    }

    [Fact]
    public void ParameterInheritanceReportsUnavailableAndReleasedInstances()
    {
        Assert.Equal(byte.MaxValue, NativeMethods.acacia_audio_event_get_inherit_parameters(1));
        Assert.NotEqual(0, (int)NativeMethods.acacia_audio_event_set_inherit_parameters(1, 1));
        var instance = new AudioEventInstance(1);
        Assert.Throws<InvalidOperationException>(() => instance.InheritParameters);
        Assert.Throws<InvalidOperationException>(() => instance.InheritParameters = true);
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.InheritParameters);
        Assert.Throws<ObjectDisposedException>(() => instance.InheritParameters = false);
    }

    [Fact]
    public void EventPlayValidationRunsBeforeAllocatingANativeInstance()
    {
        var asset = new AudioEventAsset(AssetId.New(), 1);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.PlayEvent(asset, new AudioEventPlayOptions { Volume = float.NaN })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.PlayEvent(asset, new AudioEventPlayOptions { PlaybackRate = 0 })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.PlayEvent(asset, new AudioEventPlayOptions { Quantize = Quantization.NextBeatMultiple(0) })
        );
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.PlayEvent(asset, new AudioEventPlayOptions { Placement = default(AudioPlacement) })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioPlacement.At3D(new Vector3(float.NaN, 0, 0)));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioPlacement.At2D(new Vector2(0, float.PositiveInfinity)));
        Assert.Throws<ArgumentNullException>(() => Audio.Audio.CreateEvent(null!));
        Assert.Throws<ArgumentException>(() => Audio.Audio.CreateEvent(new AudioEventAsset(AssetId.Empty, 1)));
    }

    [Fact]
    public void EventControlsRejectInvalidInputAndReportMissingRuntime()
    {
        var instance = new AudioEventInstance(1);
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetParameter(Mood, float.NaN));
        Assert.Throws<ArgumentException>(() => new AudioParameter(" "));
        Assert.Throws<ArgumentNullException>(() => instance.GetParameter(default));
        Assert.Throws<ArgumentException>(() => new AudioTransition(" "));
        Assert.Throws<ArgumentNullException>(() => instance.TriggerTransition(default));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            instance.TriggerTransition(Chorus, (AudioTransitionLatePolicy)255)
        );
        Assert.Throws<InvalidOperationException>(() => instance.TriggerTransition(Chorus));
        Assert.Throws<InvalidOperationException>(() =>
            instance.TriggerTransition(Chorus, AudioTransitionLatePolicy.WaitForReady)
        );
        Assert.Throws<InvalidOperationException>(() =>
            instance.TriggerTransition(Chorus, AudioTransitionLatePolicy.KeepDeadline)
        );
        Assert.Throws<ArgumentException>(() => instance.SetParameterLabel(Mood, ""));
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.Start(Quantization.NextBeatMultiple(0)));
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.Stop(-1));
        Assert.Throws<ArgumentException>(() => instance.SetPlacement(default));
        Assert.Throws<InvalidOperationException>(() => instance.SetPlacement(AudioPlacement.At3D(Vector3.Zero)));
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.TimelinePosition = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.TimelinePosition = double.NaN);
        Assert.Throws<InvalidOperationException>(() => instance.TimelinePosition = 1);
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.SetGlobalParameter(Intensity, float.NaN));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.GetGlobalParameter(Intensity));
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.RegisterProgrammerCallback(AssetRef<AudioEventAsset>.Empty, _ => { })
        );
        Assert.Throws<InvalidOperationException>(() => instance.State);
        Assert.Throws<InvalidOperationException>(() => instance.Dispose());
    }
}
