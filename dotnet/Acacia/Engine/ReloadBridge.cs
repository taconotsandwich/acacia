#if ACACIA_EDITOR
using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Runtime.InteropServices;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Entry points called from Rust to orchestrate hot-reload.
/// All methods are [UnmanagedCallersOnly] for direct invocation from native code.
/// </summary>
internal static partial class ReloadBridge
{
    private static byte[]? _serializedSnapshot;
    private static System.Runtime.InteropServices.GCHandle _serializedSnapshotHandle;

    /// <summary>
    /// Cached structural fingerprint of the currently loaded gameplay assembly.
    /// Used to detect whether a rebuild changed type layouts (requiring full reload)
    /// or only method bodies (allowing patch reload).
    /// </summary>
    private static string? _lastTypeFingerprint;

    /// <summary>Loads the gameplay assembly into the editor collectible ALC.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(InitializeGameplayAssembly))]
    public static unsafe int InitializeGameplayAssembly(byte* assemblyPathPtr, int assemblyPathLen)
    {
        try
        {
            ReportPlayLoadError(null);
            if (assemblyPathPtr == null || assemblyPathLen <= 0)
                return -1;

            var assemblyPath = System.Text.Encoding.UTF8.GetString(assemblyPathPtr, assemblyPathLen);
            GameplayAssemblyLoader.Initialize(assemblyPath);
            return 0;
        }
        catch (Exception ex)
        {
            var message = ex.ToString();
            ReportPlayLoadError(message);
            Console.Error.WriteLine("Acacia gameplay assembly initialize failed: " + message);
            return -2;
        }
    }

    /// <summary>
    /// Hands the native host why the gameplay assembly failed to load, or
    /// clears an earlier message when <paramref name="message"/> is null.
    /// </summary>
    private static unsafe void ReportPlayLoadError(string? message)
    {
#if !ACACIA_BROWSER
        try
        {
            if (message is null)
            {
                NativeMethods.acacia_managed_report_play_load_error(IntPtr.Zero, 0);
                return;
            }

            var bytes = System.Text.Encoding.UTF8.GetBytes(message);
            fixed (byte* ptr = bytes)
            {
                NativeMethods.acacia_managed_report_play_load_error((IntPtr)ptr, bytes.Length);
            }
        }
        catch (DllNotFoundException)
        {
            // Callers report from a catch block reached through
            // [UnmanagedCallersOnly]; an escaping exception there aborts the
            // process and loses the original error.
        }
        catch (EntryPointNotFoundException) { }
#endif
    }

    /// <summary>Unloads the editor gameplay assembly context after play mode stops.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ShutdownGameplayAssembly))]
    public static int ShutdownGameplayAssembly()
    {
        try
        {
            ClearSerializedSnapshot();
            GameplayAssemblyLoader.Shutdown();
            _lastTypeFingerprint = null;
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine("Acacia gameplay assembly shutdown failed: " + ex);
            return -1;
        }
    }

    /// <summary>Serializes all tracked script instances into a pinned byte buffer for Rust to read.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(SerializeAll))]
    public static unsafe int SerializeAll(byte** bufferPtr, int* bufferLen)
    {
        try
        {
            ClearSerializedSnapshot();
            var data = ScriptSerializer.SerializeAll();
            _serializedSnapshot = data;
            if (data.Length > 0)
            {
                _serializedSnapshotHandle = System.Runtime.InteropServices.GCHandle.Alloc(data, GCHandleType.Pinned);
                *bufferPtr = (byte*)_serializedSnapshotHandle.AddrOfPinnedObject();
                *bufferLen = data.Length;
            }
            else
            {
                *bufferPtr = null;
                *bufferLen = 0;
            }
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine("Acacia reload serialize failed: " + ex);
            ClearSerializedSnapshot();
            *bufferPtr = null;
            *bufferLen = 0;
            return -1;
        }
    }

    /// <summary>Deserializes script instance state from a Rust-provided byte buffer.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(DeserializeAll))]
    public static unsafe int DeserializeAll(byte* bufferPtr, int bufferLen)
    {
        try
        {
            if (bufferPtr == null || bufferLen <= 0)
                return 0;
            var span = new ReadOnlySpan<byte>(bufferPtr, bufferLen);
            ScriptSerializer.DeserializeAll(span);
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine("Acacia reload deserialize failed: " + ex);
            return -1;
        }
        finally
        {
            ClearSerializedSnapshot();
        }
    }

    private static void ClearSerializedSnapshot()
    {
        _serializedSnapshot = null;
        FreeSerializedSnapshotHandle();
    }

    /// <summary>Applies a metadata/IL delta patch to a loaded assembly for EnC hot-reload.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ApplyPatch))]
    public static unsafe int ApplyPatch(
        byte* assemblyNamePtr,
        int assemblyNameLen,
        byte* metadataDeltaPtr,
        int metadataDeltaLen,
        byte* ilDeltaPtr,
        int ilDeltaLen
    )
    {
        try
        {
            if (!System.Reflection.Metadata.MetadataUpdater.IsSupported)
                return -1;

            var assemblyName = System.Text.Encoding.UTF8.GetString(assemblyNamePtr, assemblyNameLen);
            var metadataDelta = new ReadOnlySpan<byte>(metadataDeltaPtr, metadataDeltaLen);
            var ilDelta = new ReadOnlySpan<byte>(ilDeltaPtr, ilDeltaLen);

            var assembly = AppDomain
                .CurrentDomain.GetAssemblies()
                .FirstOrDefault(a => a.GetName().Name == assemblyName);
            if (assembly == null)
                return -2;

            System.Reflection.Metadata.MetadataUpdater.ApplyUpdate(
                assembly,
                metadataDelta,
                ilDelta,
                ReadOnlySpan<byte>.Empty
            );
            return 0;
        }
        catch
        {
            return -3;
        }
    }

    /// <summary>Returns the reload mode: 0 for patch, 1 for full reload.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(GetReloadMode))]
    public static int GetReloadMode()
    {
        // 0 = Patch, 1 = Full

        if (!System.Reflection.Metadata.MetadataUpdater.IsSupported)
            return 1;

        var envVar = System.Environment.GetEnvironmentVariable("DOTNET_MODIFIABLE_ASSEMBLIES");
        if (!string.Equals(envVar, "debug", StringComparison.OrdinalIgnoreCase))
            return 1;

        // Compare old and new assembly metadata to decide reload mode.
        var assemblyPath = GameplayAssemblyLoader.AssemblyPath;
        if (GameplayAssemblyLoader.LoadedAssembly == null || !System.IO.File.Exists(assemblyPath))
            return 1;

        try
        {
            using var peReader = new PEReader(System.IO.File.OpenRead(assemblyPath));
            var newFingerprint = ComputeTypeFingerprint(peReader.GetMetadataReader());
            if (_lastTypeFingerprint == null)
            {
                _lastTypeFingerprint = newFingerprint;
                return 1; // First load, no baseline to compare
            }

            if (newFingerprint == _lastTypeFingerprint)
                return 0; // No structural changes, patch is safe

            return 1; // Structural change detected, full reload required
        }
        catch
        {
            return 1; // On any error, fall back to full reload
        }
    }

    /// <summary>
    /// Snapshot the current assembly's type fingerprint. Called after initial load
    /// and after each successful reload to establish the baseline for comparison.
    /// </summary>
    internal static unsafe void SnapshotFingerprint()
    {
        var assembly = GameplayAssemblyLoader.LoadedAssembly;
        if (assembly != null && assembly.TryGetRawMetadata(out byte* metadata, out int length))
            _lastTypeFingerprint = ComputeTypeFingerprint(new MetadataReader(metadata, length));
    }

    private static void FreeSerializedSnapshotHandle()
    {
        if (_serializedSnapshotHandle.IsAllocated)
        {
            _serializedSnapshotHandle.Free();
            _serializedSnapshotHandle = default;
        }
    }

    /// <summary>
    /// Produce a deterministic string fingerprint of all type definitions in an
    /// assembly's metadata, including their field names, field types, base type, and
    /// implemented interfaces. Method bodies are NOT included, so a method-body-only
    /// change produces the same fingerprint.
    /// </summary>
    private static string ComputeTypeFingerprint(MetadataReader reader)
    {
        var sb = new System.Text.StringBuilder();

        foreach (var typeHandle in reader.TypeDefinitions)
        {
            var typeDef = reader.GetTypeDefinition(typeHandle);
            var typeName = reader.GetString(typeDef.Name);
            var typeNamespace = reader.GetString(typeDef.Namespace);

            sb.Append(typeNamespace).Append('.').Append(typeName).Append(':');
            sb.Append((int)typeDef.Attributes).Append(':');

            if (!typeDef.BaseType.IsNil)
            {
                sb.Append("base=");
                sb.Append(FormatTypeRef(reader, typeDef.BaseType));
                sb.Append(':');
            }

            foreach (var ifaceHandle in typeDef.GetInterfaceImplementations())
            {
                var iface = reader.GetInterfaceImplementation(ifaceHandle);
                sb.Append("iface=");
                sb.Append(FormatTypeRef(reader, iface.Interface));
                sb.Append(':');
            }

            foreach (var fieldHandle in typeDef.GetFields())
            {
                var field = reader.GetFieldDefinition(fieldHandle);
                sb.Append("field=");
                sb.Append(reader.GetString(field.Name));
                sb.Append('/');
                sb.Append(field.Signature.GetHashCode());
                sb.Append(':');
            }

            sb.Append('\n');
        }

        return sb.ToString();
    }

    private static string FormatTypeRef(MetadataReader reader, System.Reflection.Metadata.EntityHandle handle)
    {
        if (handle.Kind == HandleKind.TypeReference)
        {
            var typeRef = reader.GetTypeReference((TypeReferenceHandle)handle);
            return reader.GetString(typeRef.Namespace) + "." + reader.GetString(typeRef.Name);
        }
        if (handle.Kind == HandleKind.TypeDefinition)
        {
            var typeDef = reader.GetTypeDefinition((TypeDefinitionHandle)handle);
            return reader.GetString(typeDef.Namespace) + "." + reader.GetString(typeDef.Name);
        }
        return handle.ToString() ?? string.Empty;
    }

    /// <summary>
    /// Prepares for a full reload by loading the rebuilt gameplay assemblies, without running
    /// them, and cleaning up dead tracking references. When this fails, the scripts that run
    /// are as they were.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(PrepareForReload))]
    public static int PrepareForReload()
    {
        try
        {
            ReportPlayLoadError(null);
            GameplayAssemblyLoader.LoadRebuilt();
            ScriptSerializer.PrepareForReload();
            return 0;
        }
        catch (Exception ex)
        {
            ReportPlayLoadError(ex.ToString());
            return -1;
        }
    }

    /// <summary>
    /// Cancels a reload refused before the old generation exited: discards the staged rebuilt
    /// assembly context and reopens managed services for the still-running play generation.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(CancelReload))]
    public static int CancelReload()
    {
        try
        {
            GameplayAssemblyLoader.DropRebuilt();
            return PlayModeRuntime.InvokeResumeGeneration();
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine("Acacia reload cancel failed: " + ex);
            return -1;
        }
    }

    /// <summary>
    /// Completes a full reload by switching to the rebuilt gameplay assemblies and resetting
    /// serializer state.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(CompleteReload))]
    public static int CompleteReload()
    {
        try
        {
            GameplayAssemblyLoader.Reload();
            ScriptSerializer.CompleteReload();
            WarnAboutMutableStaticFields();
            SnapshotFingerprint();
            return 0;
        }
        catch (Exception ex)
        {
            ReportPlayLoadError(ex.ToString());
            return -1;
        }
    }

    /// <summary>
    /// Scans the newly loaded gameplay assembly for types with mutable static fields
    /// and logs a warning for each one. Static fields are lost during a full reload
    /// because the old AssemblyLoadContext is unloaded.
    /// </summary>
    private static void WarnAboutMutableStaticFields()
    {
        var assembly = GameplayAssemblyLoader.LoadedAssembly;
        if (assembly == null)
            return;

        foreach (var type in assembly.GetTypes())
        {
            // Skip compiler-generated types (closures, async state machines, etc.)
            if (type.IsDefined(typeof(System.Runtime.CompilerServices.CompilerGeneratedAttribute), false))
                continue;

            var staticFields = type.GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic);

            foreach (var field in staticFields)
            {
                // Skip constants and readonly fields -- they are re-initialized from IL.
                if (field.IsLiteral || field.IsInitOnly)
                    continue;

                // Skip compiler-generated backing fields (e.g. auto-property backing, cached delegates).
                if (field.IsDefined(typeof(System.Runtime.CompilerServices.CompilerGeneratedAttribute), false))
                    continue;

                var typeName = type.FullName ?? type.Name;
                Debug.LogWarningAlways(
                    $"[HotReload] Mutable static field '{field.Name}' on '{typeName}' "
                        + $"will be reset to default after full reload. Consider using instance "
                        + $"fields or a serializable singleton instead."
                );
            }
        }
    }
}
#endif
