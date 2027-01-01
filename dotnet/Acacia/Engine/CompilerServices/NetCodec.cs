using System.ComponentModel;
using Acacia.Engine.Networking;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Runs the codec a type writes by hand with <see cref="INetSerializable"/>. Generated code calls it.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class NetCodec
{
    /// <summary>Reads a value with its own codec.</summary>
    public static T Read<T>(ref PostcardReader reader)
        where T : struct, INetSerializable
    {
        var net = new NetReader(reader);
        T value = default;
        value.Read(ref net);
        reader = net.Postcard;
        return value;
    }

    /// <summary>Writes <paramref name="value"/> with its own codec.</summary>
    public static void Write<T>(ref PostcardWriter writer, T value)
        where T : struct, INetSerializable
    {
        var net = new NetWriter(writer);
        value.Write(ref net);
        writer = net.Postcard;
    }
}
