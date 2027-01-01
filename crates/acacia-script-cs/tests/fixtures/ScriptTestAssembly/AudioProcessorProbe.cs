using Acacia.Engine;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Audio;

namespace ScriptTestAssembly;

public static class AudioProcessorProbe
{
    private static AudioProcessor _processor;
    private static AudioEffect _effect;
    private static WeakReference? _factory;
    private static int _disposed;
    private static int _spatialCreated;
    private static long _allocated;
    private static int _directions;
    private static bool _throw;
    private static volatile bool _running;
    private static Thread? _pressure;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    public static unsafe int RuntimeDirectory(byte* buffer, int capacity)
    {
        try
        {
            string directory = Path.GetDirectoryName(typeof(object).Assembly.Location)
                ?? throw new InvalidOperationException("CoreCLR has no runtime directory");
            byte[] bytes = System.Text.Encoding.UTF8.GetBytes(directory);
            if (buffer == null && capacity == 0) return bytes.Length;
            if (buffer == null || capacity < bytes.Length) return -2;
            bytes.CopyTo(new Span<byte>(buffer, capacity));
            return bytes.Length;
        }
        catch (Exception error) { Console.Error.WriteLine(error); return -1; }
    }

    private sealed class Factory
    {
        public IAudioEffectProcessor Create(AudioProcessorFormat format) => new Gain(format.Channels);
        public IAudioSpatializer CreateSpatial(AudioProcessorFormat format)
        {
            var spatial = new Spatial();
            Interlocked.Increment(ref _spatialCreated);
            return spatial;
        }
    }

    private sealed class Spatial : IAudioSpatializer
    {
        public ulong LatencyFrames => 0;
        public ulong TailFrames => 0;
        public void Reset() { }
        public void Dispose() => Interlocked.Increment(ref _disposed);
        public void SetDirection(float azimuthRadians, float elevationRadians)
        {
            if (!float.IsFinite(azimuthRadians) || !float.IsFinite(elevationRadians))
                throw new ArgumentException("Invalid spatial direction");
            Interlocked.Increment(ref _directions);
        }
        public void Process(Span<float> samples, int frames)
        {
            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int index = 0; index < frames * 2; index++) samples[index] *= 3;
            Interlocked.Add(ref _allocated, GC.GetAllocatedBytesForCurrentThread() - before);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    public static ulong BeginSpatial()
    {
        try
        {
            _disposed = 0;
            _spatialCreated = 0;
            _allocated = 0;
            _directions = 0;
            var factory = new Factory();
            _factory = new WeakReference(factory);
            _processor = AudioProcessors.RegisterSpatializer("managed-live-gain", factory.CreateSpatial);
            return _processor.Id;
        }
        catch (Exception error) { Console.Error.WriteLine(error); return 0; }
    }

    private sealed class Gain(int channels) : IAudioEffectProcessor
    {
        private float _gain = 1;
        private int _multiplier = 1;
        private bool _enabled = true;
        private byte _data = 1;
        public ulong LatencyFrames => 0;
        public ulong TailFrames => 0;
        public void Reset() { }
        public void Dispose() => Interlocked.Increment(ref _disposed);
        public void SetParameter(int index, AudioEffectParameterValueView value)
        {
            switch (index)
            {
                case 0: _gain = value.Float; break;
                case 1: _multiplier = value.Integer; break;
                case 2: _enabled = value.Boolean; break;
                case 3: _data = value.Data[0]; break;
                default: throw new ArgumentOutOfRangeException(nameof(index));
            }
        }
        public void Process(Span<float> samples, int frames)
        {
            if (_throw) throw new InvalidOperationException("Injected managed DSP failure");
            long before = GC.GetAllocatedBytesForCurrentThread();
            float gain = _enabled ? _gain * _multiplier * _data : 0;
            for (int index = 0; index < frames * channels; index++) samples[index] *= gain;
            Interlocked.Add(ref _allocated, GC.GetAllocatedBytesForCurrentThread() - before);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    public static ulong Begin(uint voice, byte onVoice)
    {
        try
        {
            _disposed = 0;
            _allocated = 0;
            _throw = false;
            var factory = new Factory();
            _factory = new WeakReference(factory);
            _processor = AudioProcessors.RegisterEffect("managed-live-gain", [
                new AudioEffectParameterInfo("gain", new AudioEffectParameterShape.Float(0, 4, 1)),
                new AudioEffectParameterInfo("multiplier", new AudioEffectParameterShape.Integer(1, 4, 1)),
                new AudioEffectParameterInfo("enabled", new AudioEffectParameterShape.Boolean(true)),
                new AudioEffectParameterInfo("data", new AudioEffectParameterShape.Data(1, new byte[] { 1 })),
            ], factory.Create);
            _effect = onVoice != 0
                ? new AudioVoice(voice).AddEffect(_processor)
                : default(AudioBus).AddEffect(_processor);
            return _processor.Id;
        }
        catch (Exception error) { Console.Error.WriteLine(error); return 0; }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    public static long Step(int operation)
    {
        try
        {
            switch (operation)
            {
                case 0:
                    if (_processor.Name != "managed-live-gain" || _processor.Status.LiveInstances != 1
                        || AudioProcessors.Find(_processor.Name) != _processor
                        || _processor.GetParameterInfo(3).Shape is not AudioEffectParameterShape.Data { MaxBytes: 1 })
                        return -2;
                    _effect.SetParameter(_effect.Parameters[0], 0.5f);
                    _effect.SetIntegerParameter(_effect.Parameters[1], 2);
                    _effect.SetBooleanParameter(_effect.Parameters[2], true);
                    _effect.SetDataParameter(_effect.Parameters[3], [2]);
                    try { _effect.SetIntegerParameter(_effect.Parameters[0], 2); return -3; }
                    catch (InvalidOperationException) { }
                    return 0;
                case 1: _effect.Bypass = true; return 0;
                case 2: _effect.Bypass = false; return 0;
                case 3: _processor.Unregister(); return AudioProcessors.Find("managed-live-gain") is null ? 0 : -4;
                case 4: _effect.Remove(); return 0;
                case 5:
                    GC.Collect(); GC.WaitForPendingFinalizers(); GC.Collect();
                    return _factory?.IsAlive == true ? 1 : 0;
                case 6: return _disposed;
                case 7: _throw = true; return 0;
                case 8: return checked((long)_processor.Status.FaultCount);
                case 9: return Interlocked.Read(ref _allocated);
                case 10:
                    _running = true;
                    _pressure = new Thread(() =>
                    {
                        int count = 0;
                        while (_running)
                        {
                            GC.KeepAlive(new byte[32_768]);
                            if (++count % 128 == 0) GC.Collect();
                        }
                    }) { IsBackground = true };
                    _pressure.Start();
                    return 0;
                case 11:
                    _running = false;
                    _pressure?.Join();
                    _pressure = null;
                    return 0;
                case 12: return _directions;
                case 13: return Volatile.Read(ref _spatialCreated);
                default: return -5;
            }
        }
        catch (Exception error) { Console.Error.WriteLine(error); return -1; }
    }
}
