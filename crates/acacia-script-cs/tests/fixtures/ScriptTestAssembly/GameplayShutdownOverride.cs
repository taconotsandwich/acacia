using Acacia.Engine;
using Acacia.Engine.Zones;

namespace ScriptTestAssembly;

[ZoneOverride(TypeName = "acacia.tests.GameplayShutdownOverride")]
public partial struct GameplayShutdownOverride
{
    [ZoneField]
    public SettingOverride<float> Density { get; set; }
}
