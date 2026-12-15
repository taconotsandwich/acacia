using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

internal sealed class SystemNativeLibraryProbe : INativeLibraryProbe
{
    internal static readonly SystemNativeLibraryProbe Instance = new();

    private SystemNativeLibraryProbe()
    {
    }

    public IntPtr Load(string path) => NativeLibrary.Load(path);

    public IntPtr GetMainProgramHandle() => NativeLibrary.GetMainProgramHandle();

    public bool TryGetExport(IntPtr handle, string exportName, out IntPtr address) =>
        NativeLibrary.TryGetExport(handle, exportName, out address);
}
