using System.Buffers.Binary;
using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AggregateRootWriteBatchTests
{
    [Fact]
    public void BatchCarriesCanonicalNamesAndFieldMapSignatures()
    {
        var harness = new AggregateRootWriteBatchHarness();
        byte[] transaction = harness.BuildFixedAndString();

        Assert.Equal("ACRW"u8.ToArray(), transaction.AsSpan(0, 4).ToArray());
        Assert.Equal((ushort)1, BinaryPrimitives.ReadUInt16LittleEndian(transaction.AsSpan(4)));
        Assert.Equal(2u, BinaryPrimitives.ReadUInt32LittleEndian(transaction.AsSpan(8)));

        int position = 12;
        (byte[] fixedHeader, string fixedName, byte[] fixedPayload) = ReadEntry(transaction, ref position);
        Assert.Equal((byte)0, fixedHeader[0]);
        Assert.Equal(byte.MaxValue, fixedHeader[1]);
        Assert.Equal((byte)1, fixedHeader[2]);
        Assert.Equal((ushort)6, BinaryPrimitives.ReadUInt16LittleEndian(fixedHeader.AsSpan(6)));
        Assert.Equal("Stats.Count", fixedName);
        Assert.Equal(42, BinaryPrimitives.ReadInt32LittleEndian(fixedPayload));

        (byte[] dynamicHeader, string dynamicName, byte[] dynamicPayload) = ReadEntry(transaction, ref position);
        Assert.Equal((byte)1, dynamicHeader[0]);
        Assert.Equal((byte)0, dynamicHeader[1]);
        Assert.Equal((byte)13, dynamicHeader[4]);
        Assert.Equal("Stats.Name", dynamicName);
        Assert.Equal(2, BinaryPrimitives.ReadInt32LittleEndian(dynamicPayload));
        Assert.Equal("ok", Encoding.UTF8.GetString(dynamicPayload.AsSpan(4)));
        Assert.Equal(transaction.Length, position);
    }

    [Fact]
    public void StagingFailuresOccurBeforeAnyTransactionCanBeCommitted()
    {
        var harness = new AggregateRootWriteBatchHarness();

        Assert.Throws<EncoderFallbackException>(harness.StageInvalidUnicode);
        Assert.Throws<NotSupportedException>(harness.StageCustomComparer);
        Assert.Throws<OverflowException>(harness.StageOffsetOverflow);
        Assert.Throws<InvalidOperationException>(harness.StageCodecFailure);
        Assert.Throws<InvalidOperationException>(harness.StageDuplicateField);
    }

    private static (byte[] Header, string Name, byte[] Payload) ReadEntry(
        byte[] transaction,
        ref int position)
    {
        byte[] header = transaction.AsSpan(position, 16).ToArray();
        position += 16;
        int nameLength = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(header.AsSpan(8)));
        int payloadLength = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(header.AsSpan(12)));
        string name = Encoding.UTF8.GetString(transaction, position, nameLength);
        position += nameLength;
        byte[] payload = transaction.AsSpan(position, payloadLength).ToArray();
        position += payloadLength;
        return (header, name, payload);
    }
}

internal sealed class AggregateRootWriteBatchHarness : AcaciaScript
{
    internal byte[] BuildFixedAndString() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageValue("Stats.Count", 6, 1, 42);
        batch.StageString("Stats.Name", "ok");
        return batch.Finish();
    });

    internal void StageInvalidUnicode() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageString("Stats.Name", "\ud800");
    });

    internal void StageCustomComparer() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageValue("Stats.Count", 0, 1, 99);
        var value = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase) { ["a"] = 1 };
        batch.StageDictionaryValue("Stats.Lookup", 13, 1, value);
    });

    internal void StageOffsetOverflow() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageValue("Stats.Count", ushort.MaxValue + 1, 1, 42);
    });

    internal void StageCodecFailure() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageArrayAggregate<int>(
            "Stats.Values",
            [1],
            _ => throw new InvalidOperationException("codec failed"));
    });

    internal void StageDuplicateField() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageString("Stats.Name", "first");
        batch.StageString("Stats.Name", "second");
    });

    private static void RunOnScriptThread(Action action)
        => RunOnScriptThread(() =>
        {
            action();
            return true;
        });

    private static T RunOnScriptThread<T>(Func<T> action)
    {
        T? result = default;
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                ScriptThread.MarkCurrent();
                result = action();
            }
            catch (Exception exception)
            {
                failure = exception;
            }
        });
        thread.Start();
        thread.Join();
        if (failure != null)
            System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(failure).Throw();
        return result!;
    }
}
