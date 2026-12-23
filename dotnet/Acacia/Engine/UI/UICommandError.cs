namespace Acacia.Engine.UI;

/// <summary>Why a DOM or presentation operation was refused.</summary>
public enum UICommandError : uint
{
    UnknownElement = 0,
    StaleGeneration = 1,
    WrongValueKind = 2,
    PropertyNotWritable = 3,
    TopologyMutation = 4,
    UnknownProperty = 5,
    PropertyNotReadable = 6,
    UnknownBinding = 7,
    UnknownCollection = 8,
    UnknownField = 9,
    DuplicateKey = 10,
    MissingKey = 11,
    ParentCycle = 12,
    EmptyEventType = 13,
}
