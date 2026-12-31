#nullable enable

using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// Converts between sorted <see cref="SortLayer"/> lists and the 256-bit
/// <c>[u32; 8]</c> mask carried across the 2D light C ABI.
/// </summary>
internal static class TargetSortLayerMask
{
    internal static unsafe SortLayer[] Read(uint* mask)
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

    internal static unsafe void Write(uint* mask, IReadOnlyList<SortLayer> layers)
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
