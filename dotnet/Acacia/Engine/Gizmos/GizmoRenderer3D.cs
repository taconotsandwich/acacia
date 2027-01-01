#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Gizmos;

/// <summary>
/// Draws a <see cref="RetainedGizmo3D"/> at the entity's transform each frame. Its tint multiplies
/// the recorded colors and its layers replace the recorded ones; the rest of each shape's recorded
/// style stays. The gizmo is recorded at run time and is not saved with the node.
/// </summary>
public sealed partial class GizmoRenderer3D : Component3D
{
    internal GizmoRenderer3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>Multiplies the color of each shape of the gizmo.</summary>
    public Color Tint
    {
        get => ReadData().Tint;
        set
        {
            FfiGizmoRenderer data = ReadData();
            data.Tint = value;
            WriteData(data);
        }
    }

    /// <summary>The group <see cref="GizmoConfig"/> switches and styles the gizmo by.</summary>
    public GizmoGroup Group
    {
        get => new(ReadData().Group);
        set
        {
            FfiGizmoRenderer data = ReadData();
            data.Group = value.Value;
            WriteData(data);
        }
    }

    /// <summary>The render layers the gizmo is on.</summary>
    public RenderLayerMask LayerMask
    {
        get => new(ReadData().LayerMask);
        set
        {
            FfiGizmoRenderer data = ReadData();
            data.LayerMask = value.Value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Draw what <paramref name="gizmo"/> holds now. Shapes recorded into it afterwards are drawn once
    /// it is set again; an empty gizmo draws nothing.
    /// </summary>
    public unsafe void SetGizmo(RetainedGizmo3D gizmo)
    {
        ArgumentNullException.ThrowIfNull(gizmo);
        fixed (byte* recording = gizmo.GetRecording())
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_gizmos_renderer3d_set_gizmo(
                    Entity,
                    (IntPtr)recording,
                    (UIntPtr)gizmo.GetRecording().Length
                ),
                "GizmoRenderer3D.SetGizmo failed"
            );
    }

    private unsafe FfiGizmoRenderer ReadData()
    {
        FfiGizmoRenderer data;
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_gizmos_renderer3d_get(Entity, (IntPtr)(&data)),
            "GizmoRenderer3D read failed"
        );
        return data;
    }

    private unsafe void WriteData(FfiGizmoRenderer data)
    {
        NativeErrors.ThrowIfRefused(
            NativeMethods.acacia_gizmos_renderer3d_set(Entity, (IntPtr)(&data)),
            "GizmoRenderer3D refused the value"
        );
    }
}
