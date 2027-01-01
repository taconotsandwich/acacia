using Acacia.Engine;
using Acacia.Engine.Zones;

namespace ScriptTestAssembly;

[ZoneOverride(TypeName = "acacia.tests.GameplayShutdownOverride", ResolveMode = ZoneResolveMode.Ordered)]
public partial struct GameplayShutdownOverride
{
    [ZoneField(Blend = SettingBlend.Lerp)]
    public SettingOverride<float> Density { get; set; }
}
