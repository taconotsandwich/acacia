namespace Acacia.Engine.Animation2D;

/// <summary>How a 2D skeletal track blends its keyed properties onto lower tracks or the setup pose.</summary>
public enum TrackMixBlend : byte
{
    Setup = 0,
    First = 1,
    Replace = 2,
    Add = 3,
}
