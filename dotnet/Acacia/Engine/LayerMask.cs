using System.Text;

namespace Acacia.Engine;

/// <summary>Provides utilities for working with physics/rendering layer masks.</summary>
public struct LayerMask
{
    private uint _mask;

    public static LayerMask None => new() { _mask = 0 };
    public static LayerMask All => new() { _mask = uint.MaxValue };
    public static LayerMask Default => All;

    /// <summary>The raw bitmask value.</summary>
    public uint Value
    {
        get => _mask;
        set => _mask = value;
    }

    /// <summary>Gets a layer index by name. Returns -1 if not found.</summary>
    public static unsafe int NameToLayer(string name)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            return NativeMethods.acacia_layer_get_by_name((IntPtr)ptr, bytes.Length);
        }
    }

    /// <summary>Gets the configured name for a layer index, or null when unnamed.</summary>
    public static unsafe string? LayerToName(int layer)
    {
        int required = NativeMethods.acacia_layer_get_name(layer, IntPtr.Zero, 0);
        if (required == 0)
        {
            return null;
        }

        int length = required < 0 ? -required : required;
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            int written = NativeMethods.acacia_layer_get_name(layer, (IntPtr)ptr, bytes.Length);
            return written > 0 ? Encoding.UTF8.GetString(bytes, 0, written) : null;
        }
    }

    /// <summary>Creates a bitmask from a single layer index.</summary>
    public static uint GetMask(int layer) => 1u << layer;

    /// <summary>Creates a bitmask from multiple layer names.</summary>
    public static uint GetMask(params string[] layerNames)
    {
        uint mask = 0;
        foreach (var name in layerNames)
        {
            int layer = NameToLayer(name);
            if (layer >= 0) mask |= 1u << layer;
        }
        return mask;
    }

    public static implicit operator uint(LayerMask mask) => mask._mask;
    public static implicit operator LayerMask(uint mask) => new LayerMask { _mask = mask };
    public static implicit operator LayerMask(int mask) => new LayerMask { _mask = (uint)mask };
}
