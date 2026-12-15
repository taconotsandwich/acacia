namespace Acacia.Engine.UI;

/// <summary>Which of the canonical control value shapes a value carries.</summary>
public enum UIValueKind : uint
{
    None = 0,
    Boolean = 1,
    Integer = 2,
    Number = 3,
    Text = 4,
    Color = 5,
    AssetId = 6,
    CollectionKey = 7,
    CollectionKeys = 8,
    Vec2 = 9,
    Vec3 = 10,
    Vec4 = 11,
}
