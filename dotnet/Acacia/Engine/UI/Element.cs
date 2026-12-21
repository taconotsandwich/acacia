namespace Acacia.Engine.UI;

/// <summary>A live UI element node.</summary>
[NoRustTwin("C# wraps a UI element Entity as a Node subclass; Rust uses Entity directly.")]
public class Element : Node
{
    internal Element(Entity entity)
        : base(entity) { }

    internal static Element FromWire(ulong bits) => new(new Entity(bits));

    internal static Element? FromOptionalWire(ulong bits) => bits == 0 ? null : new Element(new Entity(bits));

    public override bool Equals(object? obj) => base.Equals(obj);

    public override int GetHashCode() => base.GetHashCode();

    public static bool operator ==(Element? left, Element? right) => Equals(left, right);

    public static bool operator !=(Element? left, Element? right) => !Equals(left, right);
}
