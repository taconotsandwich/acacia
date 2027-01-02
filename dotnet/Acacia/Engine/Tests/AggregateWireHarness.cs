using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

internal abstract class AggregateWireHarness : AcaciaScript
{
    internal static byte[] Encode(float zero, float nan, string text)
    {
        AggregateFieldWriter writer = BeginAggregateWrite();
        writer.Write(0, zero);
        writer.Write(0, nan);
        writer.Write(16, text);
        return writer.Finish();
    }

    internal static (float Zero, float NaN, string Text) Decode(byte[] payload)
    {
        AggregateFieldReader reader = BeginAggregateRead(payload);
        float zero = reader.Read<float>(0);
        float nan = reader.Read<float>(0);
        string text = reader.Read<string>(16);
        reader.Finish();
        return (zero, nan, text);
    }

    internal static void DecodeOnlyFirst(byte[] payload)
    {
        AggregateFieldReader reader = BeginAggregateRead(payload);
        _ = reader.Read<float>(0);
        reader.Finish();
    }
}
