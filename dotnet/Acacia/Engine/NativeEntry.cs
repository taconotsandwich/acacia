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
    /// <paramref name="fieldMapPath"/> holds the UTF-8 path of the field map the
    /// host staged, <paramref name="fieldMapPathLength"/> bytes long; a length of
    /// zero means the host staged none.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "acacia_managed_init")]
    public static int Init(nint fieldMapPath, int fieldMapPathLength)
    {
        ScriptRuntime.SetHostFieldMapPath(fieldMapPath, fieldMapPathLength);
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
    /// Get the ABI handshake of the managed runtime: the version plus the
    /// capabilities this build carries.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "acacia_managed_version")]
    public static int GetVersion()
    {
        return ManagedAbi.Handshake;
    }
}
