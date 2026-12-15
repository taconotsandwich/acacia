
namespace Acacia.Engine.Timeline;

/// <summary>Mode for a general control clip.</summary>
public enum TimelineControlMode : byte
{
    EnableEntity = 0,
    SpawnPrefab = 1,
    DriveNestedTimeline = 2,
    DriveTimeControl = 3,
}
