using System.Globalization;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class AssertionTests
{
    [Fact]
    public void EqualityFailurePreservesValuesAndTheAuthoredCallsite()
    {
        TestFailure failure = Assert.Throws<TestFailure>(() => Expect.Equal(42, 41, "counter differs"));
        Assert.Equal("counter differs", failure.Message);
        Assert.Equal("42", failure.Expected);
        Assert.Equal("41", failure.Actual);
        Assert.EndsWith("AssertionTests.cs", failure.SourceFile);
        Assert.True(failure.SourceLine > 0);
    }

    [Fact]
    public void NumericEvidenceUsesInvariantFormatting()
    {
        CultureInfo original = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = CultureInfo.GetCultureInfo("fr-FR");
            TestFailure failure = Assert.Throws<TestFailure>(() => Expect.Equal(1.5, 2.5));
            Assert.Equal("1.5", failure.Expected);
            Assert.Equal("2.5", failure.Actual);
        }
        finally
        {
            CultureInfo.CurrentCulture = original;
        }
    }

    [Fact]
    public void NumericalAssertionsRejectNanAndInvalidTolerances()
    {
        Assert.Throws<TestFailure>(() => Expect.Near(1, double.NaN, 0.01));
        Assert.Throws<ArgumentOutOfRangeException>(() => Expect.Near(1, 1, double.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => Expect.Near(1, 1, -1));
        Expect.Near(1, 1.001, 0.01);
    }

    [Fact]
    public void SequenceFailureIdentifiesTheFirstMissingElement()
    {
        TestFailure failure = Assert.Throws<TestFailure>(() => Expect.SequenceEqual([1, 2], [1]));
        Assert.Contains("index 1", failure.Message);
        Assert.Equal("2", failure.Expected);
        Assert.Equal("<end>", failure.Actual);
    }

    [Fact]
    public void ExceptionAssertionsPreserveExpectedExceptionsAndRejectOtherTypes()
    {
        var expected = new InvalidOperationException("authored error");
        Assert.Same(expected, Expect.Throws<InvalidOperationException>(() => throw expected));
        TestFailure failure = Assert.Throws<TestFailure>(() => Expect.Throws<ArgumentException>(() => throw expected));
        Assert.Equal(typeof(ArgumentException).FullName, failure.Expected);
        Assert.Equal(typeof(InvalidOperationException).FullName, failure.Actual);
    }

    [Fact]
    public void AuthoredBudgetsAndClockMustBeUsableBeforeExecution()
    {
        new TestOptions().Validate();
        Assert.Throws<ArgumentOutOfRangeException>(() => new TestOptions { MaxFrames = 0 }.Validate());
        Assert.Throws<ArgumentOutOfRangeException>(() => new TestOptions { FrameDeltaSecs = double.NaN }.Validate());
        Assert.Throws<ArgumentOutOfRangeException>(() => new TestOptions { FixedDeltaSecs = 0 }.Validate());
        Assert.Throws<ArgumentException>(() => new TestOptions { Requires = [""] }.Validate());
    }
}
