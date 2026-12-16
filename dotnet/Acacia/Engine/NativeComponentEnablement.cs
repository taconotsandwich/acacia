namespace Acacia.Engine;

internal static class NativeComponentEnablement
{
    internal static unsafe bool Read<T>(T component)
        where T : Component, IEnableableComponent
    {
        EntityGuards.EnsureAlive(component.Entity.Inner);
        byte enabled;
        var status = NativeMethods.acacia_component_get_enabled(
            component.Entity.Inner,
            (uint)ComponentRegistry.NativeKind(component),
            (nint)(&enabled)
        );
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Component enable-state read failed", status));
        return RuntimeReferenceGuards.ReadBoolByte(enabled, nameof(IEnableableComponent.Enabled));
    }

    internal static void Write<T>(T component, bool enabled)
        where T : Component, IEnableableComponent
    {
        EntityGuards.EnsureAlive(component.Entity.Inner);
        var status = NativeMethods.acacia_component_set_enabled(
            component.Entity.Inner,
            (uint)ComponentRegistry.NativeKind(component),
            (byte)(enabled ? 1 : 0)
        );
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Component enable-state change failed", status));
    }
}
