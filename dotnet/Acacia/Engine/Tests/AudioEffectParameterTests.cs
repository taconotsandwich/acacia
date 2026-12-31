using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioEffectParameterTests
{
    [Fact]
    public void TypedParameterCallsValidateIndicesSizesAndNativeHandleErrors()
    {
        var effect = new AudioEffect(new FfiAudioEffectHandle { Generation = 1 });
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.GetParameterInfo(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.SetIntegerParameter(-1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.GetIntegerParameter(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.SetBooleanParameter(-1, true));
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.GetBooleanParameter(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.SetDataParameter(-1, []));
        Assert.Equal(
            "invalid audio parameter effect parameter: parameter type mismatch, non-finite value, or oversized data",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () => effect.SetDataParameter(0, new byte[65_537]))
                .Message
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.GetDataParameter(-1));
        Assert.Throws<InvalidOperationException>(() => effect.ParameterCount);
        Assert.Throws<InvalidOperationException>(() => effect.GetParameterInfo(0));
        Assert.Throws<InvalidOperationException>(() => effect.SetIntegerParameter(0, 1));
        Assert.Throws<InvalidOperationException>(() => effect.GetIntegerParameter(0));
        Assert.Throws<InvalidOperationException>(() => effect.SetBooleanParameter(0, true));
        Assert.Throws<InvalidOperationException>(() => effect.GetBooleanParameter(0));
        Assert.Throws<InvalidOperationException>(() => effect.SetDataParameter(0, []));
        Assert.Throws<InvalidOperationException>(() => effect.GetDataParameter(0));
        byte[] untouched = [9, 8, 7];
        Assert.Throws<InvalidOperationException>(() => effect.ReadDataParameter(0, untouched));
        Assert.Equal(new byte[] { 9, 8, 7 }, untouched);
    }
}
