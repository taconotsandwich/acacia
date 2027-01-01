#nullable enable
using System.Numerics;
using System.Text;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Connects two navmesh points that are not next to each other, such as the ends of a jump, a ladder or a
/// teleporter. Agents cross it when the way over it is the cheapest.
/// </summary>
/// <remarks>Every member throws <see cref="OffMeshLinkException"/> when the node is gone or has no link.</remarks>
public sealed partial class OffMeshLink : Component3D
{
    internal OffMeshLink(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform3D = Transform3D.For(entity);
    }

    /// <summary>The traversal start point in world space.</summary>
    public Vector3 Start
    {
        get => NavigationGuards.ToVector3(ReadData().Start);
        set
        {
            NavigationGuards.RequireFinite(value, nameof(value));
            FfiOffMeshLinkData data = ReadData();
            data.Start = NavigationGuards.ToVec3(value);
            WriteData(data, Tag);
        }
    }

    /// <summary>The traversal end point in world space.</summary>
    public Vector3 End
    {
        get => NavigationGuards.ToVector3(ReadData().End);
        set
        {
            NavigationGuards.RequireFinite(value, nameof(value));
            FfiOffMeshLinkData data = ReadData();
            data.End = NavigationGuards.ToVec3(value);
            WriteData(data, Tag);
        }
    }

    /// <summary>Whether the link can be traversed in either direction.</summary>
    public bool Bidirectional
    {
        get => ReadData().Bidirectional != 0;
        set
        {
            FfiOffMeshLinkData data = ReadData();
            data.Bidirectional = value ? (byte)1 : (byte)0;
            WriteData(data, Tag);
        }
    }

    /// <summary>Area for traversal cost calculation; <see cref="NavAreaId.Jump"/> by default.</summary>
    public NavAreaId Area
    {
        get => new(ReadData().Area);
        set
        {
            FfiOffMeshLinkData data = ReadData();
            data.Area = value.Value;
            WriteData(data, Tag);
        }
    }

    /// <summary>Width of the link (agents wider than this cannot use it).</summary>
    public float Width
    {
        get => ReadData().Width;
        set
        {
            NavigationGuards.RequirePositive(value, nameof(value));
            FfiOffMeshLinkData data = ReadData();
            data.Width = value;
            WriteData(data, Tag);
        }
    }

    /// <summary>A user-defined tag describing the link kind (e.g. "jump", "ladder").</summary>
    public string Tag
    {
        get =>
            RuntimeReferenceGuards.StrictUtf8.GetString(
                NavigationGuards.ReadList<byte>(
                    (buffer, capacity, required) =>
                        NativeMethods.acacia_nav_off_mesh_link_get_tag(Entity, buffer, capacity, required),
                    "OffMeshLink tag read failed",
                    OffMeshLinkException.From
                )
            );
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            WriteData(ReadData(), value);
        }
    }

    private unsafe FfiOffMeshLinkData ReadData()
    {
        FfiOffMeshLinkData data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_off_mesh_link_get(Entity, (nint)(&data)),
            "OffMeshLink read failed",
            OffMeshLinkException.From
        );
        return data;
    }

    private unsafe void WriteData(FfiOffMeshLinkData data, string tag)
    {
        byte[] tagBytes = Encoding.UTF8.GetBytes(tag);
        data.TagLen = (uint)tagBytes.Length;
        fixed (byte* tagPtr = tagBytes)
            NavigationGuards.ThrowIfFailed(
                NativeMethods.acacia_nav_off_mesh_link_set(Entity, (nint)(&data), (nint)tagPtr),
                "OffMeshLink write failed",
                OffMeshLinkException.From
            );
    }
}
