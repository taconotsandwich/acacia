namespace Acacia.Engine.Rendering3D;

[Flags]
public enum EnvironmentEffects : byte
{
    None = 0,
    Sky = 1,
    Fog = 2,
    Clouds = 4,
    Water = 8,
    All = Sky | Fog | Clouds | Water,
}
