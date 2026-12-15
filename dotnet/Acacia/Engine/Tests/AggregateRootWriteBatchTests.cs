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
