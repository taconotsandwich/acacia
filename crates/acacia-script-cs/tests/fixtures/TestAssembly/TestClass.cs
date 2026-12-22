using System;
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

    [UnmanagedCallersOnly(EntryPoint = "CatchNullDereference")]
    public static int CatchNullDereference()
    {
        try
        {
            return LengthOf(null!);
        }
        catch (NullReferenceException)
        {
            return -1;
        }
    }

    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    private static int LengthOf(string text) => text.Length;
}
