using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AggregateRootWriteBatchTests
{
    [Fact]
    public void BatchCarriesDeterministicFieldIdsAndCanonicalPayloads()
    {
        var harness = new AggregateRootWriteBatchHarness();
        IReadOnlyList<ScriptBatchFieldWrite> writes = harness.BuildFixedAndString();

        Assert.Collection(
            writes,
            fixedWrite =>
            {
                Assert.Equal(11u, fixedWrite.FieldId);
                Assert.Equal(6, fixedWrite.FixedOffset);
                Assert.Equal(42, System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(
                    fixedWrite.Value.Span));
            },
            dynamicWrite =>
            {
                Assert.Equal(12u, dynamicWrite.FieldId);
                Assert.Equal(-1, dynamicWrite.FixedOffset);
                Assert.Equal(2, System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(
                    dynamicWrite.Value.Span));
                Assert.Equal("ok", Encoding.UTF8.GetString(dynamicWrite.Value.Span[4..]));
            });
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

}

internal sealed class AggregateRootWriteBatchHarness : AcaciaScript
{
    internal IReadOnlyList<ScriptBatchFieldWrite> BuildFixedAndString() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageValue(11, "Stats.Count", 6, 1, 42);
        batch.StageString(12, "Stats.Name", "ok");
        return batch.FinishPacketWrites();
    });

    internal void StageInvalidUnicode() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageString(12, "Stats.Name", "\ud800");
    });

    internal void StageCustomComparer() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageValue(11, "Stats.Count", 0, 1, 99);
        var value = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase) { ["a"] = 1 };
        batch.StageDictionaryValue(13, "Stats.Lookup", 13, 1, value);
    });

    internal void StageOffsetOverflow() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageValue(11, "Stats.Count", ushort.MaxValue + 1, 1, 42);
    });

    internal void StageCodecFailure() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageArrayAggregate<int>(
            14,
            "Stats.Values",
            [1],
            _ => throw new InvalidOperationException("codec failed"));
    });

    internal void StageDuplicateField() => RunOnScriptThread(() =>
    {
        AggregateRootWriteBatch batch = BeginAggregateRootWrite();
        batch.StageString(12, "Stats.Name", "first");
        batch.StageString(12, "Stats.Name", "second");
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
