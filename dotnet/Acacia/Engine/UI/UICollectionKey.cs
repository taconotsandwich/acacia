namespace Acacia.Engine.UI;

/// <summary>
/// The stable identity of one record of a collection: a whole number or a text. The hierarchy is closed.
/// </summary>
public abstract record UICollectionKey
{
    private UICollectionKey() { }

    /// <summary>Whether the key is a whole number or a text.</summary>
    public abstract UICollectionKeyKind Kind { get; }

    /// <summary>The canonical <see cref="global::Acacia.Engine.ValueShape"/> carried by this key.</summary>
    public global::Acacia.Engine.ValueShape ValueShape =>
        this is Integer ? global::Acacia.Engine.ValueShape.Int : global::Acacia.Engine.ValueShape.String;

    /// <summary>A key that is a whole number.</summary>
    public sealed record Integer(long Value) : UICollectionKey
    {
        /// <inheritdoc />
        public override UICollectionKeyKind Kind => UICollectionKeyKind.Integer;
    }

    /// <summary>A key that is a text.</summary>
    public sealed record Text(string Value) : UICollectionKey
    {
        /// <inheritdoc />
        public override UICollectionKeyKind Kind => UICollectionKeyKind.Text;
    }
}
