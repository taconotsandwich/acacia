namespace Acacia.Engine;

[Flags]
public enum AudioEventParameterFlags : byte
{
    Global = 1,
    ReadOnly = 2,
    Velocity = 4,
    HoldOnStop = 8,
}
