namespace Acacia.Engine.Animation2D;

/// <summary>How a 2D skeletal track blends its keyed properties onto lower tracks or the setup pose.</summary>
public enum TrackMixBlend : byte
{
    Replace = 0,
    Setup = 1,
    First = 2,
    Add = 3,
}
