using System.Runtime.InteropServices;

namespace TestAssembly;

public static class TestClass
{
    [UnmanagedCallersOnly(EntryPoint = "Pong")]
    public static int Pong() => 42;

    [UnmanagedCallersOnly(EntryPoint = "Add")]
    public static int Add(int a, int b) => a + b;

    [UnmanagedCallersOnly(EntryPoint = "MetadataUpdatesSupported")]
    public static int MetadataUpdatesSupported() =>
        System.Reflection.Metadata.MetadataUpdater.IsSupported ? 1 : 0;
}
