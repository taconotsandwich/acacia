#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Identifies the kind of a typed task configuration value.</summary>
internal enum BehaviorTaskFieldKind : byte
{
    /// <summary>A <see cref="bool"/>.</summary>
    Bool = 1,

    /// <summary>An <see cref="int"/>.</summary>
    Int = 2,

    /// <summary>A finite <see cref="float"/>.</summary>
    Float = 3,

    /// <summary>A <see cref="string"/>.</summary>
    String = 4,

    /// <summary>A choice (enum) value, held as its member name so reordering keeps authored graphs valid.</summary>
    Choice = 5,

    /// <summary>An asset reference, held as its identifier.</summary>
    AssetRef = 6,

    /// <summary>A typed identifier, held as its <see cref="uint"/> value.</summary>
    Identifier = 7,
}
