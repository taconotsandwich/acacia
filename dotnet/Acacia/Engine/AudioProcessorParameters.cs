using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal sealed class AudioProcessorParameters : IDisposable
{
    private readonly List<RuntimeGCHandle> _pins = [];
    internal IntPtr Pointer { get; }
    internal uint Count { get; }

    internal AudioProcessorParameters(ReadOnlySpan<AudioEffectParameterInfo> parameters)
    {
        if (parameters.Length > 64)
            throw new ArgumentOutOfRangeException(nameof(parameters), "Processors support up to 64 parameters.");
        try
        {
            var values = new FfiAudioProcessorParameter[parameters.Length];
            for (int index = 0; index < values.Length; index++)
            {
                var parameter = parameters[index];
                ArgumentNullException.ThrowIfNull(parameter);
                ArgumentNullException.ThrowIfNull(parameter.Shape);
                byte[] name = AudioProcessors.NameBytes(parameter.Name);
                var value = new FfiAudioProcessorParameter { Name = Pin(name), NameLen = (uint)name.Length };
                switch (parameter.Shape)
                {
                    case AudioEffectParameterShape.Float number:
                        value.Info = new()
                        {
                            Shape = 0,
                            FloatMin = number.Min,
                            FloatMax = number.Max,
                            FloatDefault = number.Default,
                        };
                        break;
                    case AudioEffectParameterShape.Integer number:
                        value.Info = new()
                        {
                            Shape = 1,
                            IntMin = number.Min,
                            IntMax = number.Max,
                            IntDefault = number.Default,
                        };
                        break;
                    case AudioEffectParameterShape.Boolean boolean:
                        value.Info = new() { Shape = 2, BoolDefault = boolean.Default ? (byte)1 : (byte)0 };
                        break;
                    case AudioEffectParameterShape.Data data:
                        if (data.MaxBytes is < 0 or > 65_536 || data.Default.Length > data.MaxBytes)
                            throw new ArgumentOutOfRangeException(
                                nameof(parameters),
                                "Invalid bounded data parameter size."
                            );
                        value.Info = new() { Shape = 3, DataMaxBytes = (uint)data.MaxBytes };
                        byte[] bytes = data.Default.ToArray();
                        value.DataDefault = Pin(bytes);
                        value.DataDefaultLen = (uint)bytes.Length;
                        break;
                    default:
                        throw new ArgumentException("Unknown processor parameter shape.", nameof(parameters));
                }
                values[index] = value;
            }
            Pointer = Pin(values);
            Count = (uint)values.Length;
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    private IntPtr Pin(Array value)
    {
        if (value.Length == 0)
            return IntPtr.Zero;
        var handle = RuntimeGCHandle.Alloc(value, GCHandleType.Pinned);
        try
        {
            _pins.Add(handle);
        }
        catch
        {
            handle.Free();
            throw;
        }
        return handle.AddrOfPinnedObject();
    }

    public void Dispose()
    {
        foreach (var handle in _pins)
            handle.Free();
        _pins.Clear();
    }
}
