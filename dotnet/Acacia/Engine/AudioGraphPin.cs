namespace Acacia.Engine;

public readonly record struct AudioGraphPin(uint Node, string Pin)
{
    internal Dictionary<string, object> ToValue() => AudioSourceGraphNode.Table(("node", Node), ("pin", Pin));
}
