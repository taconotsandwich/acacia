using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Stamped by the Acacia IL weaver for every shipped script or reference layout, and for
/// each abstract script base it weaves.
/// A generic definition carries one attribute per supported closed identity.
/// </summary>
/// <remarks>
/// Each woven field the weaver removed (and replaced with a same-named property
/// that reads and writes the entity's ECS field blob) is recorded here as a
/// <c>fieldId:name:offset:size:tag</c> record, records separated by <c>;</c>. The offset
/// is the field's byte offset inside the script's field blob (the authoritative
/// layout retained in the generated <c>Acacia.Generated.EcsFieldManifest</c>);
/// <c>size</c> is the field's byte
/// width; <c>tag</c> is the ECS value type tag.
/// Fixed RID slots use tag 20. Dynamic collection rows are metadata-only markers:
/// array 240, list 241, dictionary 242, and set 243; aggregate wire roles retain
/// tag 19 inside the generated manifest and are never confused with these rows.
/// <para>
/// The attribute is metadata only: it lets host tooling (the editor inspector,
/// hot-reload, and the weaver's own equivalence tests) recover the woven-field
/// table without re-deriving it, and it documents at the IL level which fields
/// became blob-backed.
/// </para>
/// </remarks>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = true, Inherited = false)]
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("The C# weaver and source generator read this marker; Rust has no weaver.")]
public sealed class AcaciaWovenFieldsAttribute : Attribute
{
    public ulong WovenTypeId { get; }

    public ulong LayoutId { get; }

    /// <summary>
    /// The woven-field table: <c>fieldId:name:offset:size:tag</c> records joined by
    /// <c>;</c>. Empty when the type had no Tier-1 fields to weave (the attribute
    /// is empty for fieldless owners.
    /// </summary>
    public string Fields { get; }

    public AcaciaWovenFieldsAttribute(ulong typeId, ulong layoutId, string fields)
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId));
        if (layoutId == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutId));
        WovenTypeId = typeId;
        LayoutId = layoutId;
        Fields = fields ?? throw new ArgumentNullException(nameof(fields));
    }
}
