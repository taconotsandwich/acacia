using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class BlendShapeExceptionTests
{
    [Fact]
    public void ARefusalIsABlendShapeExceptionThatReadsAsTheEngineWroteIt()
    {
        const string text = "blend shape target asset is still loading; retry on a later frame";

        InvalidOperationException failure = BlendShapeException.Failure(
            StatusCode.NotReady,
            (byte)BlendShapeError.TargetsLoading,
            text
        );

        BlendShapeException refusal = Assert.IsType<BlendShapeException>(failure);
        Assert.Equal(BlendShapeError.TargetsLoading, refusal.Error);
        Assert.Equal(text, refusal.Message);
    }

    [Fact]
    public void ARefusalWithNoRecordedTextNamesItsError()
    {
        InvalidOperationException failure = BlendShapeException.Failure(
            StatusCode.InvalidArgument,
            (byte)BlendShapeError.WeightOutOfRange,
            null
        );

        BlendShapeException refusal = Assert.IsType<BlendShapeException>(failure);
        Assert.Equal(BlendShapeError.WeightOutOfRange, refusal.Error);
        Assert.Equal("Blend shape call refused: WeightOutOfRange", refusal.Message);
    }

    [Fact]
    public void AFailureThatRefusedNothingIsAPlainInvalidOperation()
    {
        InvalidOperationException failure = BlendShapeException.Failure(
            StatusCode.InternalError,
            byte.MaxValue,
            "no world pointer set"
        );

        Assert.IsType<InvalidOperationException>(failure);
        Assert.Equal("Native blend shape call failed: InternalError (no world pointer set)", failure.Message);
    }

    [Fact]
    public void EachErrorHasTheValueTheEngineSendsForIt()
    {
        BlendShapeError[] sent =
        [
            BlendShapeError.DeadNode,
            BlendShapeError.MissingRenderer,
            BlendShapeError.MissingTargets,
            BlendShapeError.UnassignedTargets,
            BlendShapeError.UncatalogedTargets,
            BlendShapeError.TargetsLoading,
            BlendShapeError.TargetsUnreadable,
            BlendShapeError.TargetsWithoutData,
            BlendShapeError.UnknownShape,
            BlendShapeError.IndexOutOfRange,
            BlendShapeError.WeightOutOfRange,
        ];

        Assert.Equal(sent, Enum.GetValues<BlendShapeError>());
        for (int value = 0; value < sent.Length; value++)
            Assert.Equal(value, (int)sent[value]);
    }
}
