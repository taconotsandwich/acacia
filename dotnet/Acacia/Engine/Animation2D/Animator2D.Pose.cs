#nullable enable
using System.Numerics;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

public sealed partial class Animator2D
{
    /// <summary>
    /// Set a persistent attachment override on <paramref name="slot"/> (passing null hides the slot).
    /// </summary>
    public unsafe void SetSlotAttachment(SlotIndex slot, string? attachmentName)
    {
        if (string.IsNullOrEmpty(attachmentName))
        {
            Animator2DException.ThrowIfFailed(
                NativeMethods.acacia_animator2d_set_slot_attachment(Entity, slot.Value, 0, IntPtr.Zero, 0),
                "Animator2D slot attachment write failed"
            );
            return;
        }
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(attachmentName);
        fixed (byte* ptr = bytes)
        {
            Animator2DException.ThrowIfFailed(
                NativeMethods.acacia_animator2d_set_slot_attachment(Entity, slot.Value, 1, (IntPtr)ptr, bytes.Length),
                "Animator2D slot attachment write failed"
            );
        }
    }

    /// <summary>Clear the persistent slot attachment override on <paramref name="slot"/>.</summary>
    public void ClearSlotAttachmentOverride(SlotIndex slot) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_slot_attachment_override(Entity, slot.Value),
            "Animator2D clear slot attachment override failed"
        );

    /// <summary>Clear all persistent slot attachment overrides.</summary>
    public void ClearSlotAttachmentOverrides() =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_slot_attachment_overrides(Entity),
            "Animator2D clear slot attachment overrides failed"
        );

    /// <summary>Read the evaluated local <see cref="BonePose2D"/> of <paramref name="bone"/>.</summary>
    public unsafe bool TryGetBoneLocalPose(BoneIndex bone, out BonePose2D pose)
    {
        byte has = 0;
        Vec2 pos;
        float rot = 0f;
        Vec2 scale;
        Vec2 shear;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_bone_local_pose(
                Entity,
                bone.Value,
                (IntPtr)(&has),
                (IntPtr)(&pos),
                (IntPtr)(&rot),
                (IntPtr)(&scale),
                (IntPtr)(&shear)
            ),
            "Animator2D bone local pose read failed"
        );
        if (Animation2DInterop.ReadBoolByte(has, nameof(TryGetBoneLocalPose)))
        {
            pose = new BonePose2D(
                new NodePose2D(new Vector2(pos.X, pos.Y), rot, new Vector2(scale.X, scale.Y)),
                new Vector2(shear.X, shear.Y)
            );
            return true;
        }
        pose = BonePose2D.Identity;
        return false;
    }

    /// <summary>Read the evaluated world-space <see cref="NodePose2D"/> of <paramref name="bone"/>.</summary>
    public unsafe bool TryGetBoneWorldPose(BoneIndex bone, out NodePose2D pose)
    {
        byte has = 0;
        Vec2 pos;
        float rot = 0f;
        Vec2 scale;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_bone_world_pose(
                Entity,
                bone.Value,
                (IntPtr)(&has),
                (IntPtr)(&pos),
                (IntPtr)(&rot),
                (IntPtr)(&scale)
            ),
            "Animator2D bone world pose read failed"
        );
        if (Animation2DInterop.ReadBoolByte(has, nameof(TryGetBoneWorldPose)))
        {
            pose = new NodePose2D(new Vector2(pos.X, pos.Y), rot, new Vector2(scale.X, scale.Y));
            return true;
        }
        pose = NodePose2D.Identity;
        return false;
    }

    /// <summary>
    /// Set a persistent local pose override on <paramref name="bone"/> blended by <paramref name="alpha"/>
    /// before constraints run.
    /// </summary>
    public unsafe void SetBoneLocalOverride(BoneIndex bone, BonePose2D pose, float alpha = 1f)
    {
        RuntimeReferenceGuards.RequireNodePose(pose.Trs, nameof(pose));
        RuntimeReferenceGuards.RequireFinite(pose.Shear, nameof(pose));
        RequireUnitWeight(alpha, nameof(alpha));
        var pos = new Vec2 { X = pose.Trs.Position.X, Y = pose.Trs.Position.Y };
        var scale = new Vec2 { X = pose.Trs.Scale.X, Y = pose.Trs.Scale.Y };
        var shear = new Vec2 { X = pose.Shear.X, Y = pose.Shear.Y };
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_bone_local_override(
                Entity,
                bone.Value,
                (IntPtr)(&pos),
                pose.Trs.Rotation,
                (IntPtr)(&scale),
                (IntPtr)(&shear),
                alpha
            ),
            "Animator2D bone local override write failed"
        );
    }

    /// <summary>Clear the persistent local pose override on <paramref name="bone"/>.</summary>
    public void ClearBoneOverride(BoneIndex bone) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_bone_override(Entity, bone.Value),
            "Animator2D clear bone override failed"
        );

    /// <summary>Clear all persistent bone local pose overrides.</summary>
    public void ClearBoneOverrides() =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_bone_overrides(Entity),
            "Animator2D clear bone overrides failed"
        );

    /// <summary>Sample the active <c>Point</c> attachment on <paramref name="slot"/> in world space.</summary>
    public unsafe bool TrySamplePointAttachment(SlotIndex slot, out NodePose2D worldPose)
    {
        byte has = 0;
        Vec2 pos;
        float rot = 0f;
        Vec2 scale;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_sample_point_attachment(
                Entity,
                slot.Value,
                (IntPtr)(&has),
                (IntPtr)(&pos),
                (IntPtr)(&rot),
                (IntPtr)(&scale)
            ),
            "Animator2D point attachment sample failed"
        );
        if (Animation2DInterop.ReadBoolByte(has, nameof(TrySamplePointAttachment)))
        {
            worldPose = new NodePose2D(new Vector2(pos.X, pos.Y), rot, new Vector2(scale.X, scale.Y));
            return true;
        }
        worldPose = NodePose2D.Identity;
        return false;
    }

    /// <summary>
    /// Hit-test <paramref name="worldPoint"/> against active deformed <c>BoundingBox</c> attachments
    /// in reverse draw order, returning the topmost hit slot.
    /// </summary>
    public unsafe bool TryHitTestBoundingBox(Vector2 worldPoint, out SlotIndex hitSlot)
    {
        RuntimeReferenceGuards.RequireFinite(worldPoint, nameof(worldPoint));
        var pt = new Vec2 { X = worldPoint.X, Y = worldPoint.Y };
        byte has = 0;
        ushort slot = 0;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_hit_test_bounding_box(
                Entity,
                (IntPtr)(&pt),
                (IntPtr)(&has),
                (IntPtr)(&slot)
            ),
            "Animator2D bounding box hit test failed"
        );
        if (Animation2DInterop.ReadBoolByte(has, nameof(TryHitTestBoundingBox)))
        {
            hitSlot = new SlotIndex(slot);
            return true;
        }
        hitSlot = default;
        return false;
    }
}
