using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Entry point for NativeAOT builds. Called once by the Rust engine
/// when loading the NativeAOT-compiled shared library.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class NativeEntry
{
    /// <summary>
    /// Initialize the managed side. Returns 0 on success, non-zero on failure.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "acacia_managed_init")]
    public static int Init()
    {
        try
        {
            ScriptRuntime.BeginScriptRegistration();
            GeneratedReferenceFactoryRegistration.RegisterAll();
            if (ScriptRuntime.HasNativeRegistrationHost)
            {
                ScriptRegistration.RegisterAll();
                ScriptRuntime.LoadFieldMapForRegisteredScripts();
                DataRegistration.RegisterAll();
            }
            else
            {
                ScriptRegistration.RegisterManagedFactories();
            }

            GeneratedScriptSerializer.Register();
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex);
            return -1;
        }
    }

    /// <summary>
    /// Get the version of the managed runtime.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "acacia_managed_version")]
    public static int GetVersion()
    {
        return 4;
    }
}
