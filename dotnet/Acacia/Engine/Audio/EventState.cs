namespace Acacia.Engine.Audio;

public enum EventState : byte
{
    Created = 0,
    Playing = 1,
    Sustaining = 2,
    Stopping = 3,
    Stopped = 4,
}
