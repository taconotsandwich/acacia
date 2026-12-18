namespace Acacia.Engine.Audio;

public readonly record struct AudioGraphValue
{
    public AudioGraphSignalKind Kind { get; }
    public float Float { get; }
    public int Integer { get; }
    public bool Boolean { get; }

    public AudioGraphValue(float value)
    {
        Kind = AudioGraphSignalKind.Float;
        Float = value;
    }

    public AudioGraphValue(int value)
    {
        Kind = AudioGraphSignalKind.Integer;
        Integer = value;
    }

    public AudioGraphValue(bool value)
    {
        Kind = AudioGraphSignalKind.Boolean;
        Boolean = value;
    }

    internal Dictionary<string, object> ToValue() =>
        AudioSourceGraphNode.Table(
            ("type", Kind.ToString().ToLowerInvariant()),
            (
                "value",
                Kind switch
                {
                    AudioGraphSignalKind.Float => (object)Float,
                    AudioGraphSignalKind.Integer => Integer,
                    AudioGraphSignalKind.Boolean => Boolean,
                    _ => throw new InvalidOperationException("Invalid graph value type."),
                }
            )
        );
}
