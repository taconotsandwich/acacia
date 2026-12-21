#nullable enable

namespace Acacia.Engine.Animation3D;

public abstract record TagPayloadValue
{
    private TagPayloadValue() { }

    public sealed record Float(float Value) : TagPayloadValue;

    public sealed record Int(int Value) : TagPayloadValue;

    public sealed record Bool(bool Value) : TagPayloadValue;

    public sealed record String(string Value) : TagPayloadValue;

    public sealed record Vector3(System.Numerics.Vector3 Value) : TagPayloadValue;

    public sealed record AssetRef(AssetId Value) : TagPayloadValue;
}
