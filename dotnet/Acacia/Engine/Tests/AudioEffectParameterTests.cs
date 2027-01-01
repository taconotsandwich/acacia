using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioEffectParameterTests
{
    [Fact]
    public void TypedParameterCallsValidateSizesAndNativeHandleErrors()
    {
        var effect = new AudioEffect(new FfiAudioEffectHandle { Generation = 1 });
        AudioEffectParameterId parameter = AudioGainParam.GainDb;
        Assert.Equal(
            "invalid audio parameter effect parameter: parameter type mismatch, non-finite value, or oversized data",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () => effect.SetDataParameter(parameter, new byte[65_537]))
                .Message
        );
        Assert.Throws<InvalidOperationException>(() => effect.Parameters);
        Assert.Throws<InvalidOperationException>(() => effect.FindParameter("gain_db"));
        Assert.Throws<ArgumentException>(() => effect.FindParameter(""));
        foreach (AudioEffectParameterId id in new[] { parameter, default })
        {
            Assert.Throws<InvalidOperationException>(() => effect.GetParameterInfo(id));
            Assert.Throws<InvalidOperationException>(() => effect.SetParameter(id, 1));
            Assert.Throws<InvalidOperationException>(() => effect.GetParameter(id));
            Assert.Throws<InvalidOperationException>(() => effect.SetIntegerParameter(id, 1));
            Assert.Throws<InvalidOperationException>(() => effect.GetIntegerParameter(id));
            Assert.Throws<InvalidOperationException>(() => effect.SetBooleanParameter(id, true));
            Assert.Throws<InvalidOperationException>(() => effect.GetBooleanParameter(id));
            Assert.Throws<InvalidOperationException>(() => effect.SetDataParameter(id, []));
            Assert.Throws<InvalidOperationException>(() => effect.GetDataParameter(id));
            byte[] untouched = [9, 8, 7];
            Assert.Throws<InvalidOperationException>(() => effect.ReadDataParameter(id, untouched));
            Assert.Equal(new byte[] { 9, 8, 7 }, untouched);
        }
    }

    [Fact]
    public void AParameterEnumNamesTheKindOfItsEffect()
    {
        AudioEffectParameterId id = AudioPeakingParam.GainDb;
        Assert.Equal(AudioEffectKind.Peaking, id.Kind);
        Assert.Equal((int)AudioPeakingParam.GainDb, id.Index);
        Assert.Equal(id, AudioEffectParameterId.FromCode(id.Code));
        Assert.NotEqual(id, AudioEffectParameterId.At(AudioEffectKind.Gain, id.Index));
        Assert.Equal(1u << 16, ((AudioEffectParameterId)AudioLowPassParam.Cutoff).Code);
        Assert.Throws<InvalidOperationException>(() => default(AudioEffectParameterId).Kind);
        Assert.Equal("None", default(AudioEffectParameterId).ToString());
        foreach (uint code in new[] { 0u, 1u, 0xffffu, uint.MaxValue })
            Assert.Throws<InvalidOperationException>(() => AudioEffectParameterId.FromCode(code));
    }
}
