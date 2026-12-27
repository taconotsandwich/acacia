#nullable enable
using System.Numerics;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Attaches a 2D entity's world transform to a named bone or point-attachment
/// slot on an <see cref="Animator2D"/>.
/// </summary>
public sealed partial class SocketAttachment2D : Component2D
{
    internal SocketAttachment2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native SocketAttachment2D wrapper, throwing if absent.</summary>
    public static SocketAttachment2D Of(Entity entity) =>
        ComponentRegistry.TryGet<SocketAttachment2D>(entity, out var socket)
            ? socket!
            : throw new InvalidOperationException("Entity does not have a SocketAttachment2D component.");

    /// <summary>
    /// Optional explicit <see cref="Animator2D"/> source entity, or null to resolve nearest ancestor.
    /// </summary>
    public unsafe Entity? Source
    {
        get
        {
            byte has = 0;
            Entity source = default;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_get_source(Entity, (IntPtr)(&has), (IntPtr)(&source)),
                "SocketAttachment2D source read failed"
            );
            return Animation2DInterop.ReadBoolByte(has, nameof(Source)) ? source : null;
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_set_source(
                    Entity,
                    value.HasValue ? (byte)1 : (byte)0,
                    value ?? default
                ),
                "SocketAttachment2D source write failed"
            );
    }

    /// <summary>Target bone name when <see cref="SlotName"/> is empty.</summary>
    public string BoneName
    {
        get =>
            Animation2DInterop.ReadUtf8(
                (ptr, cap, len) => NativeMethods.acacia_socket_attachment2d_get_bone_name(Entity, ptr, cap, len),
                "SocketAttachment2D bone name read failed"
            );
        set =>
            Animation2DInterop.WriteUtf8(
                value,
                (ptr, len) => NativeMethods.acacia_socket_attachment2d_set_bone_name(Entity, ptr, len),
                "SocketAttachment2D bone name write failed"
            );
    }

    /// <summary>
    /// Target point-attachment slot name; takes precedence over <see cref="BoneName"/> when non-empty.
    /// </summary>
    public string SlotName
    {
        get =>
            Animation2DInterop.ReadUtf8(
                (ptr, cap, len) => NativeMethods.acacia_socket_attachment2d_get_slot_name(Entity, ptr, cap, len),
                "SocketAttachment2D slot name read failed"
            );
        set =>
            Animation2DInterop.WriteUtf8(
                value,
                (ptr, len) => NativeMethods.acacia_socket_attachment2d_set_slot_name(Entity, ptr, len),
                "SocketAttachment2D slot name write failed"
            );
    }

    /// <summary>Local position offset applied after the socket pose.</summary>
    public unsafe Vector2 OffsetPosition
    {
        get
        {
            Vec2 raw;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_get_offset_position(Entity, (IntPtr)(&raw)),
                "SocketAttachment2D offset position read failed"
            );
            return new Vector2(raw.X, raw.Y);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            var raw = new Vec2 { X = value.X, Y = value.Y };
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_set_offset_position(Entity, (IntPtr)(&raw)),
                "SocketAttachment2D offset position write failed"
            );
        }
    }

    /// <summary>Local rotation offset (radians) applied after the socket pose.</summary>
    public unsafe float OffsetRotation
    {
        get
        {
            float rotation = 0f;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_get_offset_rotation(Entity, (IntPtr)(&rotation)),
                "SocketAttachment2D offset rotation read failed"
            );
            return rotation;
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_set_offset_rotation(Entity, value),
                "SocketAttachment2D offset rotation write failed"
            );
        }
    }

    /// <summary>Local scale offset applied after the socket pose.</summary>
    public unsafe Vector2 OffsetScale
    {
        get
        {
            Vec2 raw;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_get_offset_scale(Entity, (IntPtr)(&raw)),
                "SocketAttachment2D offset scale read failed"
            );
            return new Vector2(raw.X, raw.Y);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            var raw = new Vec2 { X = value.X, Y = value.Y };
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_socket_attachment2d_set_offset_scale(Entity, (IntPtr)(&raw)),
                "SocketAttachment2D offset scale write failed"
            );
        }
    }

    /// <summary>Combined local offset pose (position, rotation, scale).</summary>
    public NodePose2D LocalOffset
    {
        get => new(OffsetPosition, OffsetRotation, OffsetScale);
        set
        {
            RuntimeReferenceGuards.RequireNodePose(value, nameof(value));
            OffsetPosition = value.Position;
            OffsetRotation = value.Rotation;
            OffsetScale = value.Scale;
        }
    }
}
