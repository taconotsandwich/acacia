namespace Acacia.Engine.Timeline;

/// <summary>Kind of object a timeline binding slot accepts.</summary>
public enum TimelineBindingKind : byte
{
    Entity = 0,
    Timeline = 1,
    Asset = 2,
    CameraRig = 3,
    TimeControl = 4,
}
