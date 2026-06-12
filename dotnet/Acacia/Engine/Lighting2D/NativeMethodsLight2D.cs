using System.Runtime.InteropServices;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// Hand-written P/Invoke declarations for the 2D lighting FFI surface.
/// Mirrors the pattern in <c>AudioNativeMethods.cs</c>.
/// </summary>
internal static class NativeMethodsLight2D
{
#if ACACIA_BROWSER
    private const string LibName = "acacia_web_bridge";
#else
    private const string LibName = "acacia_ffi";
#endif

    /// <summary>
    /// Read whichever 2D light component (<see cref="PointLight2D"/>,
    /// <see cref="DirectionalLight2D"/>, or <see cref="AmbientLight2D"/>) the
    /// entity carries into <paramref name="out"/>.
    /// </summary>
    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_light2d_get(Entity entity, IntPtr @out);

    /// <summary>
    /// Write an <see cref="FfiLight2D"/> to the appropriate 2D light component
    /// on the entity. If the context is deferred the write is buffered.
    /// </summary>
    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_light2d_set(Entity entity, IntPtr data);

    /// <summary>
    /// Read the polygon vertices of a <c>ShadowCaster2D</c> component into
    /// <paramref name="buf"/>. Pass <paramref name="cap"/> = 0 and
    /// <paramref name="buf"/> = <see cref="IntPtr.Zero"/> to query the vertex
    /// count without copying. Returns <c>usize::MAX</c> (i.e.
    /// <see cref="UIntPtr.MaxValue"/>) on error.
    /// </summary>
    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint acacia_shadow_caster2d_get(Entity entity, IntPtr buf, nuint cap);

    /// <summary>
    /// Replace the polygon vertices of the entity's <c>ShadowCaster2D</c>.
    /// Passing <paramref name="len"/> = 0 empties the polygon (equivalent to
    /// <see cref="acacia_shadow_caster2d_clear"/>).
    /// </summary>
    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_shadow_caster2d_set(Entity entity, IntPtr verts, nuint len);

    /// <summary>Clear (empty) the polygon of a <c>ShadowCaster2D</c> component.</summary>
    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_shadow_caster2d_clear(Entity entity);
}
