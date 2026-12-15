// Hand-written network codecs. A struct that implements INetSerializable is
// written and read by its own methods wherever a message, struct or RPC sends
// it, in place of the codec the generator would build from its fields.
// NetWriter and NetReader expose the postcard primitives those methods need;
// the generated code reaches them through Write and Read below.

namespace Acacia.Engine.Networking;

/// <summary>A struct that writes and reads its own wire form.</summary>
public interface INetSerializable
{
    /// <summary>Writes the value.</summary>
    void Write(ref NetWriter writer);

    /// <summary>Reads the value <see cref="Write"/> wrote, into a default instance.</summary>
    void Read(ref NetReader reader);
}
