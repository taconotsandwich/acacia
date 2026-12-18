using Acacia.Engine.Zones;

namespace Acacia.Engine.Audio;

/// <summary>Zone override configuring a normalized reverb send contribution.</summary>
[ZoneOverride(TypeName = "acacia.audio.ReverbSend", ResolveMode = ZoneResolveMode.Normalized)]
public partial struct AudioReverbSend
{
    public AudioReverbSend() { }

    [ZoneField(Blend = SettingBlend.Step, NameScope = "audio.bus")]
    public SettingOverride<string> Bus { get; set; } = SettingOverride<string>.Inherit(string.Empty);

    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0 })]
    public SettingOverride<float> Level { get; set; } = SettingOverride<float>.Inherit(1.0f);

    [ZoneField(Blend = SettingBlend.Step, Range = new double[] { 0.0, 255.0 })]
    public SettingOverride<uint> ListenerMask { get; set; } = SettingOverride<uint>.Inherit(0xFFu);

    [ZoneField(Blend = SettingBlend.Lerp, Units = "seconds", Range = new double[] { 0.0, 60.0 })]
    public SettingOverride<float> FadeSeconds { get; set; } = SettingOverride<float>.Inherit(0.05f);
}
