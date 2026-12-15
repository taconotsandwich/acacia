namespace Acacia.Engine.UI;

/// <summary>One key of a collection-valued control.</summary>
public readonly record struct UICollectionKey(UICollectionKeyKind Kind, long Integer, string Text)
{
    /// <summary>The canonical <see cref="global::Acacia.Engine.ValueShape"/> carried by this key.</summary>
    public global::Acacia.Engine.ValueShape ValueShape =>
        Kind == UICollectionKeyKind.Integer
            ? global::Acacia.Engine.ValueShape.Int
            : global::Acacia.Engine.ValueShape.String;
}
