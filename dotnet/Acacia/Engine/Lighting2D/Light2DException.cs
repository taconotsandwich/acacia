#nullable enable

using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting2D;

/// <summary>A 2D light refused a value and keeps the one it had.</summary>
public sealed class Light2DException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>The rule the value broke.</summary>
    public Light2DError Error { get; }

    private Light2DException(Light2DError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native set of a 2D light failed with: a <see cref="Light2DException"/> for a refused
    /// value, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_light2d_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new Light2DException((Light2DError)error, message);
    }

    internal static unsafe SortLayer[] ReadTargetSortLayers(uint* mask)
    {
        int count = 0;
        for (int i = 0; i < 8; i++)
            count += BitOperations.PopCount(mask[i]);
        if (count == 0)
            return Array.Empty<SortLayer>();
        var layers = new SortLayer[count];
        int written = 0;
        for (int i = 0; i < 8; i++)
        {
            uint word = mask[i];
            int baseIndex = i << 5;
            while (word != 0)
            {
                int bit = BitOperations.TrailingZeroCount(word);
                layers[written++] = new SortLayer((byte)(baseIndex + bit));
                word &= word - 1;
            }
        }
        return layers;
    }

    internal static unsafe void WriteTargetSortLayers(uint* mask, IReadOnlyList<SortLayer> layers)
    {
        ArgumentNullException.ThrowIfNull(layers);
        for (int i = 0; i < 8; i++)
            mask[i] = 0;
        for (int i = 0; i < layers.Count; i++)
        {
            byte index = layers[i].Index;
            mask[index >> 5] |= 1u << (index & 31);
        }
    }
}
