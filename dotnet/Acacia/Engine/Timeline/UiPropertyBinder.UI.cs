using Acacia.Engine.UI;

namespace Acacia.Engine.Timeline;

internal static partial class UiPropertyTimelinePort
{
    static partial void RegisterBuiltInPort() => Register(NativeUiPropertyTimelinePort.Instance);
}

internal sealed class NativeUiPropertyTimelinePort : IUiPropertyTimelinePort
{
    public static readonly NativeUiPropertyTimelinePort Instance = new();

    private NativeUiPropertyTimelinePort() { }

    public bool TryResolveElement(EntityRef canvas, string selector, out ulong slot, out uint generation)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(selector);
        FfiUiElementTarget target;
        StatusCode status;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_ui_timeline_resolve_element(
                    canvas.Inner,
                    (nint)ptr,
                    bytes.Length,
                    (nint)(&target));
            }
        }
        if (status == StatusCode.ReferenceNotFound || status == StatusCode.InvalidArgument)
        {
            slot = 0;
            generation = 0;
            return false;
        }
        NativeErrors.ThrowIfFailed(status, "Failed to resolve UI timeline element selector");
        slot = target.Slot;
        generation = target.Generation;
        return slot != 0 && generation != 0;
    }

    public void SetTimelineOverride(EntityRef canvas, ulong slot, uint generation, string propertyName, bool active)
    {
        byte[] prop = RuntimeReferenceGuards.StrictUtf8.GetBytes(propertyName);
        unsafe
        {
            fixed (byte* ptr = prop)
            {
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_ui_timeline_override_set(
                        canvas.Inner,
                        slot,
                        generation,
                        (nint)ptr,
                        prop.Length,
                        active ? (byte)1 : (byte)0),
                    "Failed to update UI timeline override");
            }
        }
    }

    public void WriteLayerValue(
        EntityRef canvas,
        ulong slot,
        uint generation,
        string propertyName,
        UiPropertyValueKind kind,
        float x,
        float y,
        float z,
        float w)
    {
        byte[] prop = RuntimeReferenceGuards.StrictUtf8.GetBytes(propertyName);
        unsafe
        {
            fixed (byte* ptr = prop)
            {
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_ui_timeline_value_set(
                        canvas.Inner,
                        slot,
                        generation,
                        (nint)ptr,
                        prop.Length,
                        (byte)kind,
                        x,
                        y,
                        z,
                        w),
                    "Failed to write UI timeline property value");
            }
        }
    }
}
