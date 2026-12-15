namespace Acacia.Engine;

/// <summary>Controls when gameplay update phases execute.</summary>
public enum FrameUpdateMode : byte
{
    Continuous = 0,
    OnDemand = 1,
}
