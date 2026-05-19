namespace Acacia.Engine;

internal static partial class NativeMethods
{
    static NativeMethods() => NativeLibraryResolver.EnsureInstalled();
}
