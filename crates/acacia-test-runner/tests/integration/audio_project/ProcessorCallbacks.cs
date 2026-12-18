using Acacia.Engine;
using System.Runtime.CompilerServices;
using Acacia.Engine.Audio;

internal sealed class ProcessorCounts
{
    internal int MinimumDspFrames = 256;
    internal int LastDspFrames;
    internal int Created;
    internal int Disposed;
    internal int InvalidFormat;
    internal int DisposedWhileProcessing;
    internal int DirectionCalls;
    internal long ProcessCalls;
    internal long CallbackAllocatedBytes;
    internal bool Fail;
    internal readonly List<WeakReference> Instances = [];
}

internal sealed class ProcessorFactory(ProcessorCounts counts)
{
    internal IAudioEffectProcessor CreateEffect(AudioProcessorFormat format)
    {
        counts.LastDspFrames = format.MaxFrames;
        if (format.Channels != 2 || format.SampleRate != 48_000 || format.MaxFrames < counts.MinimumDspFrames)
            counts.InvalidFormat++;
        var instance = new GainProcessor(counts, format);
        counts.Instances.Add(new WeakReference(instance));
        counts.Created++;
        return instance;
    }

    internal IAudioSpatializer CreateSpatializer(AudioProcessorFormat format)
    {
        if (format != new AudioProcessorFormat(1, 2, 48_000)) counts.InvalidFormat++;
        var instance = new DirectionProcessor(counts);
        counts.Instances.Add(new WeakReference(instance));
        counts.Created++;
        return instance;
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    internal static (AudioProcessor Processor, WeakReference Root) Register(
        string name, ProcessorCounts counts, bool spatializer = false)
    {
        var factory = new ProcessorFactory(counts);
        AudioProcessor processor = spatializer
            ? AudioProcessors.RegisterSpatializer(name, factory.CreateSpatializer)
            : AudioProcessors.RegisterEffect(name, [
                new AudioEffectParameterInfo("gain", new AudioEffectParameterShape.Float(0, 4, 1)),
                new AudioEffectParameterInfo("steps", new AudioEffectParameterShape.Integer(1, 4, 1)),
                new AudioEffectParameterInfo("enabled", new AudioEffectParameterShape.Boolean(true)),
                new AudioEffectParameterInfo("factor", new AudioEffectParameterShape.Data(4, new byte[] { 1 })),
            ], factory.CreateEffect);
        return (processor, new WeakReference(factory));
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    internal static WeakReference RejectDuplicate(string name, ProcessorCounts counts)
    {
        var factory = new ProcessorFactory(counts);
        AudioProcessor unexpected;
        try {
            unexpected = AudioProcessors.RegisterEffect(name, [], factory.CreateEffect);
        }
        catch (InvalidOperationException) { return new WeakReference(factory); }
        unexpected.Unregister();
        throw new InvalidOperationException("Duplicate processor registration succeeded");
    }

    private sealed class GainProcessor(ProcessorCounts counts, AudioProcessorFormat format) : IAudioEffectProcessor
    {
        private float gain;
        private int steps;
        private bool enabled;
        private byte factor;
        private bool processing;

        public void Process(Span<float> samples, int frames)
        {
            Volatile.Write(ref processing, true);
            try {
                if (counts.Fail) throw new InvalidOperationException("Injected managed DSP failure");
                if (frames > format.MaxFrames || samples.Length != frames * format.Channels)
                    counts.InvalidFormat++;
                long allocated = GC.GetAllocatedBytesForCurrentThread();
                float scale = enabled ? gain * steps * factor : 0;
                foreach (ref float sample in samples) sample *= scale;
                counts.CallbackAllocatedBytes += GC.GetAllocatedBytesForCurrentThread() - allocated;
                counts.ProcessCalls++;
            }
            finally { Volatile.Write(ref processing, false); }
        }

        public void SetParameter(int index, AudioEffectParameterValueView value)
        {
            switch (index) {
                case 0: gain = value.Float; break;
                case 1: steps = value.Integer; break;
                case 2: enabled = value.Boolean; break;
                case 3: factor = value.Data[0]; break;
                default: throw new ArgumentOutOfRangeException(nameof(index));
            }
        }

        public void Reset() { }
        public ulong LatencyFrames => 0;
        public ulong TailFrames => 0;
        public void Dispose()
        {
            if (Volatile.Read(ref processing)) counts.DisposedWhileProcessing++;
            counts.Disposed++;
        }
    }

    private sealed class DirectionProcessor(ProcessorCounts counts) : IAudioSpatializer
    {
        private float direction;
        private bool processing;

        public void Process(Span<float> samples, int frames)
        {
            Volatile.Write(ref processing, true);
            try {
                if (frames != 1 || samples.Length != 2) counts.InvalidFormat++;
                long allocated = GC.GetAllocatedBytesForCurrentThread();
                samples[0] = 0.2f + direction;
                samples[1] = -0.1f;
                counts.CallbackAllocatedBytes += GC.GetAllocatedBytesForCurrentThread() - allocated;
                counts.ProcessCalls++;
            }
            finally { Volatile.Write(ref processing, false); }
        }

        public void SetDirection(float azimuth, float elevation)
        {
            if (!float.IsFinite(azimuth) || !float.IsFinite(elevation)) counts.InvalidFormat++;
            direction = MathF.Abs(azimuth) / MathF.PI * 0.1f;
            counts.DirectionCalls++;
        }

        public void Reset() { }
        public ulong LatencyFrames => 0;
        public ulong TailFrames => 0;
        public void Dispose()
        {
            if (Volatile.Read(ref processing)) counts.DisposedWhileProcessing++;
            counts.Disposed++;
        }
    }
}
