namespace Acacia.Engine;

/// <summary>Controls when rendering phases execute and a frame is presented.</summary>
public enum FrameRenderMode : byte
{
    Continuous = 0,
    OnDemand = 1,
}
