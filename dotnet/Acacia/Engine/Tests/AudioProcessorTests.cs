using System.Runtime.CompilerServices;
using Acacia.Engine.Audio;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;

public unsafe class AudioProcessorTests
{
    private sealed class Counts
    {
        public int Created;
        public int Disposed;
        public bool Fail;
    }

    private sealed class Gain(Counts counts) : IAudioEffectProcessor, IAudioSpatializer
    {
        public float GainValue = 1;
        public int Steps = 1;
        public bool Enabled = true;
        public byte Data = 1;

        public void Process(Span<float> samples, int frames)
        {
            if (counts.Fail)
                throw new InvalidOperationException("processor failed");
            for (int i = 0; i < samples.Length; i++)
                samples[i] *= Enabled ? GainValue * Steps * Data : 0;
        }

        public void Reset()
        {
            if (counts.Fail)
                throw new InvalidOperationException();
            GainValue = 1;
        }

        public ulong LatencyFrames => counts.Fail ? throw new InvalidOperationException() : 3ul;
        public ulong TailFrames => counts.Fail ? throw new InvalidOperationException() : 8ul;

        public void SetDirection(float azimuth, float elevation) => GainValue = azimuth + elevation;

        public void SetParameter(int index, AudioEffectParameterValueView value)
        {
            if (counts.Fail)
                throw new InvalidOperationException();
            switch (index)
            {
                case 0:
                    GainValue = value.Float;
                    break;
                case 1:
                    Steps = value.Integer;
                    break;
                case 2:
                    Enabled = value.Boolean;
                    break;
                case 3:
                    Data = value.Data[0];
                    break;
                default:
                    throw new ArgumentOutOfRangeException(nameof(index));
            }
        }

        public void Dispose()
        {
            counts.Disposed++;
            if (counts.Fail)
                throw new InvalidOperationException();
        }
    }

    private sealed class Factory(Counts counts)
    {
        public IAudioProcessor Create(AudioProcessorFormat format)
        {
            Assert.Equal(new AudioProcessorFormat(8, 2, 48_000), format);
            counts.Created++;
            return new Gain(counts);
        }
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (FfiAudioProcessorDescriptor, WeakReference) Descriptor(Counts counts, bool effect = true)
    {
        var factory = new Factory(counts);
        Func<AudioProcessorFormat, IAudioProcessor> callback = factory.Create;
        var handle = RuntimeGCHandle.Alloc(callback);
        return (AudioProcessorThunks.Descriptor(RuntimeGCHandle.ToIntPtr(handle), effect), new WeakReference(factory));
    }

    private static void Collect()
    {
        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference FailedRegistration()
    {
        var owner = new Factory(new Counts());
        Assert.Throws<InvalidOperationException>(() =>
            AudioProcessors.RegisterEffect("unavailable", [], format => (IAudioEffectProcessor)owner.Create(format))
        );
        return new WeakReference(owner);
    }

    [Fact]
    public void NativeCallbacksKeepStateRootedAndProcessWithoutManagedAllocations()
    {
        var counts = new Counts();
        var (descriptor, weak) = Descriptor(counts);
        var create = (delegate* unmanaged[Cdecl]<IntPtr, FfiAudioProcessorFormat*, IntPtr*, byte>)descriptor.Create;
        var process = (delegate* unmanaged[Cdecl]<IntPtr, float*, uint, byte>)descriptor.Process;
        var set = (delegate* unmanaged[Cdecl]<IntPtr, uint, FfiAudioEffectParameterValueView*, byte>)
            descriptor.SetParam;
        var reset = (delegate* unmanaged[Cdecl]<IntPtr, byte>)descriptor.Reset;
        var latency = (delegate* unmanaged[Cdecl]<IntPtr, ulong*, byte>)descriptor.LatencyFrames;
        var destroy = (delegate* unmanaged[Cdecl]<IntPtr, void>)descriptor.Destroy;
        var release = (delegate* unmanaged[Cdecl]<IntPtr, void>)descriptor.ReleaseContext;
        var format = new FfiAudioProcessorFormat
        {
            MaxFrames = 8,
            Channels = 2,
            SampleRate = 48_000,
        };
        Collect();
        Assert.True(weak.IsAlive);
        float* samples = stackalloc float[16];
        for (int cycle = 0; cycle < 16; cycle++)
        {
            IntPtr instance = IntPtr.Zero;
            Assert.Equal(1, create(descriptor.Context, &format, &instance));
            try
            {
                Collect();
                var value = new FfiAudioEffectParameterValueView { Kind = 0, FloatValue = 0.5f };
                Assert.Equal(1, set(instance, 0, &value));
                value = new() { Kind = 1, IntValue = 3 };
                Assert.Equal(1, set(instance, 1, &value));
                value = new() { Kind = 2, BoolValue = 1 };
                Assert.Equal(1, set(instance, 2, &value));
                byte data = 2;
                value = new()
                {
                    Kind = 3,
                    Data = (IntPtr)(&data),
                    DataLen = 1,
                };
                Assert.Equal(1, set(instance, 3, &value));
                data = 0;
                value = new() { Kind = 1, IntValue = 2 };
                Assert.Equal(0, set(instance, 0, &value));
                new Span<float>(samples, 16).Fill(1);
                Assert.Equal(1, process(instance, samples, 8));
                Assert.Equal(3, samples[0]);
                ulong frames = 0;
                Assert.Equal(1, latency(instance, &frames));
                Assert.Equal(3ul, frames);
                Assert.Equal(1, reset(instance));
                for (int i = 0; i < 100; i++)
                    process(instance, samples, 8);
                long before = GC.GetAllocatedBytesForCurrentThread();
                for (int i = 0; i < 1_000; i++)
                {
                    new Span<float>(samples, 16).Fill(1);
                    process(instance, samples, 8);
                    reset(instance);
                    latency(instance, &frames);
                }
                Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
                counts.Fail = true;
                Assert.Equal(0, process(instance, samples, 8));
                Assert.Equal(0, reset(instance));
                Assert.Equal(0, latency(instance, &frames));
                Assert.Equal(0, set(instance, 1, &value));
            }
            finally
            {
                destroy(instance);
                counts.Fail = false;
            }
        }
        Assert.Equal(16, counts.Created);
        Assert.Equal(16, counts.Disposed);
        release(descriptor.Context);
        Collect();
        Assert.False(weak.IsAlive);
    }

    [Fact]
    public void SpatialCallbacksUseTheSameRootingAndContainCreationFailure()
    {
        var counts = new Counts();
        var (descriptor, _) = Descriptor(counts, false);
        var create = (delegate* unmanaged[Cdecl]<IntPtr, FfiAudioProcessorFormat*, IntPtr*, byte>)descriptor.Create;
        var direction = (delegate* unmanaged[Cdecl]<IntPtr, float, float, byte>)AudioProcessorThunks.DirectionCallback;
        var process = (delegate* unmanaged[Cdecl]<IntPtr, float*, uint, byte>)descriptor.Process;
        var destroy = (delegate* unmanaged[Cdecl]<IntPtr, void>)descriptor.Destroy;
        var release = (delegate* unmanaged[Cdecl]<IntPtr, void>)descriptor.ReleaseContext;
        var format = new FfiAudioProcessorFormat
        {
            MaxFrames = 8,
            Channels = 2,
            SampleRate = 48_000,
        };
        IntPtr instance = IntPtr.Zero;
        try
        {
            Assert.Equal(IntPtr.Zero, descriptor.SetParam);
            Assert.Equal(1, create(descriptor.Context, &format, &instance));
            Assert.Equal(1, direction(instance, 0.5f, 0.25f));
            float* samples = stackalloc float[2] { 1, 1 };
            Assert.Equal(1, process(instance, samples, 1));
            Assert.Equal(0.75f, samples[0]);
            IntPtr rejected = new(99);
            format.SampleRate = uint.MaxValue;
            Assert.Equal(0, create(descriptor.Context, &format, &rejected));
            Assert.Equal(IntPtr.Zero, rejected);
        }
        finally
        {
            if (instance != IntPtr.Zero)
                destroy(instance);
            release(descriptor.Context);
        }
    }

    [Fact]
    public void RegistryCallsValidateArgumentsAndReportMissingNativeWorld()
    {
        Func<AudioProcessorFormat, IAudioEffectProcessor> factory = _ =>
            throw new InvalidOperationException("must not create");
        Assert.Equal(
            "invalid audio parameter native audio processor: processor name must contain 1..256 bytes without NUL",
            AudioExceptionTests
                .Refused<AudioError.InvalidParameter>(() => AudioProcessors.RegisterEffect("", [], factory))
                .Message
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioProcessors.RegisterEffect("bad\0name", [], factory)
        );
        Assert.Throws<ArgumentNullException>(() => AudioProcessors.RegisterEffect("gain", [], null!));
        Assert.Equal(
            "invalid audio parameter native audio processor: too many processor parameters",
            AudioExceptionTests
                .Refused<AudioError.InvalidParameter>(() =>
                    AudioProcessors.RegisterEffect("gain", new AudioEffectParameterInfo[65], factory)
                )
                .Message
        );
        var level = new AudioEffectParameterShape.Float(0, 1, 1);
        foreach (
            (AudioEffectParameterInfo parameter, string message) in new (AudioEffectParameterInfo, string)[]
            {
                (new("", level), "effect parameter: parameter name must contain 1..256 bytes without NUL"),
                (new("bad\0name", level), "effect parameter: parameter name must contain 1..256 bytes without NUL"),
                (new(new string('音', 86), level), "native audio processor: invalid processor metadata buffer"),
                (
                    new("data", new AudioEffectParameterShape.Data(65_537, ReadOnlyMemory<byte>.Empty)),
                    "native audio processor: invalid processor data capacity"
                ),
                (
                    new("data", new AudioEffectParameterShape.Data(1, new byte[2])),
                    "native audio processor: invalid processor metadata buffer"
                ),
            }
        )
            Assert.Equal(
                $"invalid audio parameter {message}",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() =>
                        AudioProcessors.RegisterEffect("gain", [parameter], factory)
                    )
                    .Message
            );
        Assert.Throws<InvalidOperationException>(() => AudioProcessors.RegisterEffect("gain", [], factory));
        Assert.Throws<InvalidOperationException>(() => AudioProcessors.List());
        Assert.Throws<InvalidOperationException>(() => AudioProcessors.Find("gain"));
        var processor = new AudioProcessor(999);
        Assert.Throws<InvalidOperationException>(() => processor.Status);
        Assert.Throws<InvalidOperationException>(() => processor.Name);
        Assert.Throws<InvalidOperationException>(() => processor.Unregister());
        Assert.Throws<ArgumentOutOfRangeException>(() => processor.GetParameterInfo(-1));
        Assert.Throws<InvalidOperationException>(() => processor.GetParameterInfo(0));
        var failed = FailedRegistration();
        Collect();
        Assert.False(failed.IsAlive);
    }

    [Fact]
    public void NativePluginCallsValidatePathsAndReportInvalidHandles()
    {
        Assert.Throws<ArgumentException>(() => AudioPlugins.Load(""));
        Assert.Throws<ArgumentException>(() => AudioPlugins.Load("bad\0path"));
        Assert.Throws<InvalidOperationException>(() => AudioPlugins.Load("missing-audio-plugin"));
        Assert.Throws<InvalidOperationException>(() => AudioPlugins.List());
        var plugin = new AudioPlugin(999);
        Assert.Throws<InvalidOperationException>(() => plugin.Name);
        Assert.Throws<InvalidOperationException>(() => plugin.Path);
        Assert.Throws<InvalidOperationException>(() => plugin.Processors);
        Assert.Throws<InvalidOperationException>(() => plugin.Unload());
    }
}
