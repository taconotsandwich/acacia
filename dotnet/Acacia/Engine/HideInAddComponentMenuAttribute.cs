namespace Acacia.Engine;

/// <summary>Leaves a script out of the editor's Add Component menu.</summary>
/// <remarks>
/// The script still attaches from code and by name, serializes with its node,
/// and shows in the inspector. It cannot also carry
/// <see cref="AddComponentMenuAttribute"/>.
/// </remarks>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
[NoRustTwin("Rust declares no add-component menu attribute.")]
public sealed class HideInAddComponentMenuAttribute : Attribute { }
