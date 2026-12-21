namespace Acacia.Engine.UI;

/// <summary>Why a DOM or presentation operation was refused.</summary>
public enum UICommandError : uint
{
    UnknownElement = 0,
    StaleGeneration = 1,
    WrongValueKind = 2,
    PropertyNotWritable = 3,
    TopologyMutation = 4,
    TransactionRejected = 5,
    UnknownProperty = 6,
    PropertyNotReadable = 7,
}
