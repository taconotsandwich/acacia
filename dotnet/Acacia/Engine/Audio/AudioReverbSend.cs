using Acacia.Engine.Zones;

namespace Acacia.Engine.Audio;

/// <summary>Zone override configuring a normalized reverb send contribution.</summary>
[ZoneOverride(TypeName = "acacia.audio.ReverbSend", ResolveMode = ZoneResolveMode.Normalized)]
public partial struct AudioReverbSend
{
    public AudioReverbSend() { }

    [ZoneField(Blend = ZoneBlend.Step, NameScope = "audio.bus")]
    public ZoneValue<string> Bus { get; set; } = ZoneValue<string>.Inherit(string.Empty);

    [ZoneField(Blend = ZoneBlend.Lerp, Range = new double[] { 0.0 })]
    public ZoneValue<float> Level { get; set; } = ZoneValue<float>.Inherit(1.0f);

    [ZoneField(Blend = ZoneBlend.Step, Range = new double[] { 0.0, 255.0 })]
    public ZoneValue<uint> ListenerMask { get; set; } = ZoneValue<uint>.Inherit(0xFFu);

    [ZoneField(Blend = ZoneBlend.Lerp, Units = "seconds", Range = new double[] { 0.0, 60.0 })]
    public ZoneValue<float> FadeSeconds { get; set; } = ZoneValue<float>.Inherit(0.05f);
}
