namespace Acacia.Engine.Audio;

/// <summary>
/// A value at an absolute DSP sample; the automation target defines its meaning. Shape controls the transition to the
/// following point.
/// </summary>
public readonly record struct AudioAutomationPoint(ulong DspSample, float Value, CurveShape Shape = CurveShape.Linear)
{
    internal FfiAudioAutomationPoint ToNative()
    {
        AudioGuards.RequireParameter(float.IsFinite(Value), "automation points", "automation value must be finite");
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
