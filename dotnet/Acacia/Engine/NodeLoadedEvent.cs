namespace Acacia.Engine;

/// <summary>Raised after a node has been fully loaded.</summary>
public readonly struct NodeLoadedEvent
{
    /// <summary>The name of the node that was loaded.</summary>
    public string NodeName { get; }

    public NodeLoadedEvent(string nodeName)
    {
        NodeName = nodeName;
    }
}
