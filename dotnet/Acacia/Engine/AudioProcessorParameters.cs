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
        AudioGuards.RequireParameter(
            parameters.Length <= 64,
            "native audio processor",
            "too many processor parameters"
        );
        byte[][] names = new byte[parameters.Length][];
        for (int index = 0; index < parameters.Length; index++)
        {
            var parameter = parameters[index];
            ArgumentNullException.ThrowIfNull(parameter);
            ArgumentNullException.ThrowIfNull(parameter.Shape);
            ArgumentNullException.ThrowIfNull(parameter.Name);
            names[index] = RuntimeReferenceGuards.StrictUtf8.GetBytes(parameter.Name);
            RequireMetadata(names[index].Length <= 256);
            if (parameter.Shape is AudioEffectParameterShape.Data data)
            {
                AudioGuards.RequireParameter(
                    data.MaxBytes is >= 0 and <= 65_536,
                    "native audio processor",
                    "invalid processor data capacity"
                );
                RequireMetadata(data.Default.Length <= data.MaxBytes);
            }
        }
        try
        {
            var values = new FfiAudioProcessorParameter[parameters.Length];
            for (int index = 0; index < values.Length; index++)
            {
                var parameter = parameters[index];
                byte[] name = names[index];
                AudioGuards.RequireParameter(
                    name.Length != 0 && !name.AsSpan().Contains((byte)0),
                    "effect parameter",
                    "parameter name must contain 1..256 bytes without NUL"
                );
                ArgumentException.ThrowIfNullOrWhiteSpace(parameter.Name);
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

    private static void RequireMetadata(bool valid) =>
        AudioGuards.RequireParameter(valid, "native audio processor", "invalid processor metadata buffer");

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
