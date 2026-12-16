namespace Acacia.Engine;

internal static class LayerNameLookup
{
    /// <summary>Gets a layer index by name. Returns -1 if not found.</summary>
    internal static unsafe int NameToLayer(byte domain, string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            int layer = NativeMethods.acacia_layer_get_by_name(domain, (IntPtr)ptr, bytes.Length);
            if (layer < -1 || layer > 31)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Failed to resolve layer name", StatusCode.InternalError)
                );
            return layer;
        }
    }

    /// <summary>Gets the configured name for a layer index, or null when unnamed.</summary>
    internal static unsafe string? LayerToName(byte domain, int layer)
    {
        RequireLayerIndex(layer, nameof(layer));
        int required = NativeMethods.acacia_layer_get_name(domain, layer, IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to read layer name", StatusCode.InternalError)
            );
        if (required == 0)
        {
            return null;
        }

        int length = required < 0 ? -required : required;
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            int written = NativeMethods.acacia_layer_get_name(domain, layer, (IntPtr)ptr, bytes.Length);
            if (written == int.MinValue)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Failed to read layer name", StatusCode.InternalError)
                );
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
    internal static uint GetMask(byte domain, params string[] layerNames)
    {
        ArgumentNullException.ThrowIfNull(layerNames);
        uint mask = 0;
        for (int i = 0; i < layerNames.Length; i++)
        {
            string name = layerNames[i];
            RuntimeReferenceGuards.RequireName(name, $"{nameof(layerNames)}[{i}]");
            int layer = NameToLayer(domain, name);
            if (layer < 0)
                throw new ArgumentException($"Unknown layer: {name}", nameof(layerNames));
            mask |= 1u << layer;
        }
        return mask;
    }

    private static void RequireLayerIndex(int layer, string name)
    {
        if (layer is < 0 or > 31)
            throw new ArgumentOutOfRangeException(name, layer, $"{name} must be in [0, 31].");
    }
}
