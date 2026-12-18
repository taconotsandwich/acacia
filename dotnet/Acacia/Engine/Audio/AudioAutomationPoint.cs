namespace Acacia.Engine.Audio;

/// <summary>
/// A value at an absolute DSP sample; the automation target defines its meaning. Shape controls the transition to the
/// following point.
/// </summary>
public readonly record struct AudioAutomationPoint(ulong DspSample, float Value, FadeShape Shape = FadeShape.Linear)
{
    internal FfiAudioAutomationPoint ToNative()
    {
        RuntimeReferenceGuards.RequireFinite(Value, nameof(Value));
        if (!EnumGuards.IsDefined(Shape))
            throw new ArgumentOutOfRangeException(nameof(Shape));
        return new FfiAudioAutomationPoint
        {
            DspSample = DspSample,
            Value = Value,
            Shape = (byte)Shape,
        };
    }
}
