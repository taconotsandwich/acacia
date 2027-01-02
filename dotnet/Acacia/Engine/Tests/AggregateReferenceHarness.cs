using System.Buffers.Binary;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Tests;

internal abstract class AggregateReferenceHarness : AcaciaScript
{
    internal static byte[] Encode(Node? value)
    {
        AggregateFieldWriter writer = BeginAggregateWrite();
        writer.WriteNode(value);
        return writer.Finish();
    }

    internal static Node? Decode(byte[] payload)
    {
        AggregateFieldReader reader = BeginAggregateRead(payload);
        Node? value = reader.ReadNode<Node>();
        reader.Finish();
        return value;
    }

    internal static byte[] Payload(Guid value)
    {
        byte[] payload = new byte[20];
        BinaryPrimitives.WriteInt32LittleEndian(payload, 16);
        GuidBytes(value).CopyTo(payload, 4);
        return payload;
    }

    private static byte[] GuidBytes(Guid value) =>
        ScriptCollectionCodec<Guid>.CreateReference(18, id => id, id => id).Encode(value);
}
