namespace Acacia.Engine.Audio;

/// <summary>A typed value of a source graph input, constant or sample-and-hold.</summary>
public abstract record AudioGraphValue
{
    private AudioGraphValue() { }

    public static implicit operator AudioGraphValue(float value) => new Float(value);

    public static implicit operator AudioGraphValue(int value) => new Integer(value);

    public static implicit operator AudioGraphValue(bool value) => new Boolean(value);

    public sealed record Float(float Value) : AudioGraphValue;

    public sealed record Integer(int Value) : AudioGraphValue;

    public sealed record Boolean(bool Value) : AudioGraphValue;

    internal Dictionary<string, object> ToValue() =>
        this switch
        {
            Float v => AudioSourceGraphNode.Table(("type", "float"), ("value", v.Value)),
            Integer v => AudioSourceGraphNode.Table(("type", "integer"), ("value", v.Value)),
            Boolean v => AudioSourceGraphNode.Table(("type", "boolean"), ("value", v.Value)),
            _ => throw new InvalidOperationException("Unknown graph value."),
        };
}
