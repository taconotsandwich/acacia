namespace Acacia.Engine.Tests;

internal interface INativeLibraryProbe
{
    IntPtr Load(string path);

    IntPtr GetMainProgramHandle();

    bool TryGetExport(IntPtr handle, string exportName, out IntPtr address);
}
