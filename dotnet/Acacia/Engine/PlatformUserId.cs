namespace Acacia.Engine;

public readonly record struct PlatformUserId(ulong Value)
{
    public bool IsNone => Value == 0;
}
