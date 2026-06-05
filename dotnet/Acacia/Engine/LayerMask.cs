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
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            int layer = NativeMethods.acacia_layer_get_by_name((IntPtr)ptr, bytes.Length);
            if (layer < -1 || layer > 31)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to resolve layer name", StatusCode.InternalError));
            return layer;
        }
    }

    /// <summary>Gets the configured name for a layer index, or null when unnamed.</summary>
    public static unsafe string? LayerToName(int layer)
    {
        RequireLayerIndex(layer, nameof(layer));
        int required = NativeMethods.acacia_layer_get_name(layer, IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read layer name", StatusCode.InternalError));
        if (required == 0)
        {
            return null;
        }

        int length = required < 0 ? -required : required;
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            int written = NativeMethods.acacia_layer_get_name(layer, (IntPtr)ptr, bytes.Length);
            if (written == int.MinValue)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read layer name", StatusCode.InternalError));
            if (written < 0 || written > bytes.Length)
                throw new InvalidOperationException("Native layer-name buffer contract was violated.");
            return written > 0 ? RuntimeReferenceGuards.StrictUtf8.GetString(bytes, 0, written) : null;
        }
    }

    /// <summary>Creates a bitmask from a single layer index.</summary>
    public static uint GetMask(int layer)
    {
        RequireLayerIndex(layer, nameof(layer));
        return 1u << layer;
    }

    /// <summary>Creates a bitmask from multiple layer names.</summary>
    public static uint GetMask(params string[] layerNames)
    {
        ArgumentNullException.ThrowIfNull(layerNames);
        uint mask = 0;
        for (int i = 0; i < layerNames.Length; i++)
        {
            string name = layerNames[i];
            RuntimeReferenceGuards.RequireName(name, $"{nameof(layerNames)}[{i}]");
            int layer = NameToLayer(name);
            if (layer >= 0) mask |= 1u << layer;
        }
        return mask;
    }

    private static void RequireLayerIndex(int layer, string name)
    {
        if (layer is < 0 or > 31)
            throw new ArgumentOutOfRangeException(name, layer, $"{name} must be in [0, 31].");
    }

    public static implicit operator uint(LayerMask mask) => mask._mask;
    public static implicit operator LayerMask(uint mask) => new LayerMask { _mask = mask };
    public static implicit operator LayerMask(int mask) => new LayerMask { _mask = (uint)mask };
}
