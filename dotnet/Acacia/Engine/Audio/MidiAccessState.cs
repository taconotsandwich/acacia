namespace Acacia.Engine.Audio;

public enum MidiAccessState : byte
{
    Unsupported,
    Undetermined,
    Pending,
    Granted,
    Denied,
    Failed,
}
