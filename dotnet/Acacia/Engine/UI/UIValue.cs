using System.Collections.Immutable;
using System.Numerics;

namespace Acacia.Engine.UI;

/// <summary>One canonical typed control value. The hierarchy is closed.</summary>
public abstract record UIValue
{
    private UIValue() { }

    /// <summary>Which shape this value has.</summary>
    public abstract UIValueKind Kind { get; }

    /// <summary>
    /// The canonical <see cref="global::Acacia.Engine.ValueShape"/> this value projects onto,
    /// or <see langword="null"/> when empty.
    /// </summary>
    public global::Acacia.Engine.ValueShape? ValueShape =>
        this switch
        {
            None => null,
            Boolean => global::Acacia.Engine.ValueShape.Bool,
            Integer => global::Acacia.Engine.ValueShape.Int,
            Number => global::Acacia.Engine.ValueShape.Float,
            Text => global::Acacia.Engine.ValueShape.String,
            Color => global::Acacia.Engine.ValueShape.Color,
            AssetId => global::Acacia.Engine.ValueShape.Asset,
            CollectionKey(var key) => key.ValueShape,
            CollectionKeys => global::Acacia.Engine.ValueShape.List,
            Vec2 => global::Acacia.Engine.ValueShape.Vec2,
            Vec3 => global::Acacia.Engine.ValueShape.Vec3,
            Vec4 => global::Acacia.Engine.ValueShape.Vec4,
            _ => null,
        };

    /// <summary>The control has no value.</summary>
    public sealed record None : UIValue
    {
        /// <summary>The only absent value there is.</summary>
        public static None Instance { get; } = new();

        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.None;
    }

    /// <summary>A checked or unchecked state.</summary>
    public sealed record Boolean(bool Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Boolean;
    }

    /// <summary>A whole number.</summary>
    public sealed record Integer(long Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Integer;
    }

    /// <summary>A finite real number.</summary>
    public sealed record Number(double Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Number;
    }

    /// <summary>UTF-8 text.</summary>
    public sealed record Text(string Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Text;
    }

    /// <summary>An authored sRGB RGBA color.</summary>
    public sealed record Color(Mathematics.Color Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Color;
    }

    /// <summary>An asset identifier.</summary>
    public sealed record AssetId(global::Acacia.Engine.AssetId Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.AssetId;
    }

    /// <summary>One selected collection key.</summary>
    public sealed record CollectionKey(UICollectionKey Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.CollectionKey;
    }

    /// <summary>Several selected collection keys.</summary>
    public sealed record CollectionKeys(ImmutableArray<UICollectionKey> Values) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.CollectionKeys;
    }

    /// <summary>A two-component float vector.</summary>
    public sealed record Vec2(Vector2 Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Vec2;
    }

    /// <summary>A three-component float vector.</summary>
    public sealed record Vec3(Vector3 Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Vec3;
    }

    /// <summary>A four-component float vector.</summary>
    public sealed record Vec4(Vector4 Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Vec4;
    }
}
