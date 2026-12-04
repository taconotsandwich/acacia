using Acacia.Engine.Zones;

namespace ScriptTestAssembly;

[ZoneOverride(TypeName = "acacia.tests.GameplayShutdownOverride")]
public partial struct GameplayShutdownOverride
{
    [ZoneField]
    public ZoneValue<float> Density { get; set; }
}
