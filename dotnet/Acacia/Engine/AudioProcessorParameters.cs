using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;
using System.Runtime.InteropServices;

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
                byte[] name = AudioProcessors.NameBytes(parameter.Name);
                var value = new FfiAudioProcessorParameter { Name = Pin(name), NameLen = (uint)name.Length };
                AudioEffectParameterShape shape = parameter.Shape;
                switch (shape.Kind)
                {
                    case AudioEffectParameterShapeKind.Float:
                        value.Info = new()
                        {
                            Shape = 0,
                            FloatMin = shape.FloatMin,
                            FloatMax = shape.FloatMax,
                            FloatDefault = shape.FloatDefault,
                        };
                        break;
                    case AudioEffectParameterShapeKind.Integer:
                        value.Info = new()
                        {
                            Shape = 1,
                            IntMin = shape.IntegerMin,
                            IntMax = shape.IntegerMax,
                            IntDefault = shape.IntegerDefault,
                        };
                        break;
                    case AudioEffectParameterShapeKind.Boolean:
                        value.Info = new() { Shape = 2, BoolDefault = shape.BooleanDefault ? (byte)1 : (byte)0 };
                        break;
                    case AudioEffectParameterShapeKind.Data:
                        if (shape.MaxBytes is < 0 or > 65_536 || shape.DataDefault.Length > shape.MaxBytes)
                            throw new ArgumentOutOfRangeException(nameof(parameters), "Invalid bounded data parameter size.");
                        value.Info = new() { Shape = 3, DataMaxBytes = (uint)shape.MaxBytes };
                        byte[] bytes = shape.DataDefault.ToArray();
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
        catch { Dispose(); throw; }
    }

    private IntPtr Pin(Array value)
    {
        if (value.Length == 0) return IntPtr.Zero;
        var handle = RuntimeGCHandle.Alloc(value, GCHandleType.Pinned);
        try { _pins.Add(handle); }
        catch { handle.Free(); throw; }
        return handle.AddrOfPinnedObject();
    }

    public void Dispose()
    {
        foreach (var handle in _pins) handle.Free();
        _pins.Clear();
    }
}
