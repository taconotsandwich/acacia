namespace Acacia.Engine;

public enum AudioEffectLoadState
{
    Ready = 0,
    NeedsImpulse = 1,
    Loading = 2,
    Failed = 3,
}
