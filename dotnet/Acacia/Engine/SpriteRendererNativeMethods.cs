using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class NativeMethods
{
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_sprite_renderer2d_set_flip_x(Entity entity, byte flip);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte acacia_sprite_renderer2d_get_flip_x(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_sprite_renderer2d_set_flip_y(Entity entity, byte flip);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte acacia_sprite_renderer2d_get_flip_y(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_sprite_renderer2d_set_visible(Entity entity, byte visible);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte acacia_sprite_renderer2d_get_visible(Entity entity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern StatusCode acacia_sprite_renderer2d_set_sorting_order(Entity entity, int order);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_sprite_renderer2d_get_sorting_order(Entity entity);
}
