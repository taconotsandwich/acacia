using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Text;

namespace Acacia.Engine;

/// <summary>
/// Public API consumed by source-generated registration code in user assemblies.
/// Wraps internal P/Invoke calls so user projects never need unsafe blocks or
/// access to internal engine types.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class ScriptRuntime
{
    private const string FieldMapPathEnvironmentVariable = "ACACIA_MANAGED_FIELD_MAP_PATH";

    private static bool _fieldMapLoaded;
    private static readonly List<string> s_explicitFieldMapPaths = new();
    private static readonly Dictionary<ulong, ManagedScriptFactory> s_factoriesById = new();
    private static readonly Dictionary<string, ManagedScriptFactory> s_factoriesByName =
        new(StringComparer.Ordinal);
    private static readonly Dictionary<Type, ulong> s_typeIdsByManagedType = new();

    private sealed class ManagedScriptFactory
    {
        internal ManagedScriptFactory(ulong typeId, string name, byte callbackMask, Func<AcaciaScript> create)
        {
            TypeId = typeId;
            Name = name;
            CallbackMask = callbackMask;
            Create = create;
        }

        internal ulong TypeId { get; }
        internal string Name { get; }
        internal byte CallbackMask { get; }
        internal Func<AcaciaScript> Create { get; }
    }

    private static class ScriptTypeSlot<T>
    {
        internal static bool Registered;
        internal static ulong TypeId;
    }

    public static bool HasNativeRegistrationHost =>
        NativeLibraryResolver.MainProgramHasNativeRegistrationFfi;

    public static void RegisterScript(ulong typeId, string name, byte callbackMask)
    {
        unsafe
        {
            byte[] bytes = Encoding.UTF8.GetBytes(name);
            fixed (byte* ptr = bytes)
            {
                NativeMethods.acacia_script_register_type(
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)ptr,
                    bytes.Length,
                    callbackMask);
            }
        }
    }

    public static void RegisterScriptFactory(
        ulong typeId,
        string name,
        byte callbackMask,
        Func<AcaciaScript> create)
    {
        RegisterScript(typeId, name, callbackMask);
        RegisterManagedScriptFactory(typeId, name, callbackMask, create);
    }

    public static void RegisterManagedScriptFactory(
        ulong typeId,
        string name,
        byte callbackMask,
        Func<AcaciaScript> create)
    {
        ArgumentNullException.ThrowIfNull(create);
        var factory = new ManagedScriptFactory(typeId, name, callbackMask, create);
        s_factoriesById[typeId] = factory;
        s_factoriesByName[name] = factory;
    }

    public static void RegisterManagedScriptFactory<T>(
        ulong typeId,
        string name,
        byte callbackMask,
        Func<T> create)
        where T : AcaciaScript
    {
        ScriptTypeSlot<T>.Registered = true;
        ScriptTypeSlot<T>.TypeId = typeId;
        s_typeIdsByManagedType[typeof(T)] = typeId;
        Func<AcaciaScript> factory = create;
        RegisterManagedScriptFactory(typeId, name, callbackMask, factory);
    }

    internal static bool TryCreateScriptByName(
        string name,
        out ulong typeId,
        out byte callbackMask,
        out AcaciaScript? instance)
    {
        if (s_factoriesByName.TryGetValue(name, out var factory))
        {
            typeId = factory.TypeId;
            callbackMask = factory.CallbackMask;
            instance = factory.Create();
            return true;
        }

        typeId = 0;
        callbackMask = 0;
        instance = null;
        return false;
    }

    internal static bool TryGetScriptTypeId(AcaciaScript instance, out ulong typeId)
    {
        if (s_typeIdsByManagedType.TryGetValue(instance.GetType(), out typeId))
            return true;

        var typeName = ScriptSerializer.GeneratedTypeName?.Invoke(instance);
        if (typeName != null && s_factoriesByName.TryGetValue(typeName, out var factory))
        {
            typeId = factory.TypeId;
            return true;
        }

        typeId = 0;
        return false;
    }

    internal static bool TryGetRegisteredScriptTypeId<T>(out ulong typeId)
    {
        typeId = ScriptTypeSlot<T>.TypeId;
        return ScriptTypeSlot<T>.Registered;
    }

    internal static void ClearManagedScriptFactories()
    {
        s_factoriesById.Clear();
        s_factoriesByName.Clear();
        s_typeIdsByManagedType.Clear();
    }

    internal static void ResetFieldMapLoadState()
    {
        _fieldMapLoaded = false;
    }

    internal static void ClearFieldMapCandidatePaths()
    {
        s_explicitFieldMapPaths.Clear();
        Environment.SetEnvironmentVariable(FieldMapPathEnvironmentVariable, null);
    }

    internal static void AddFieldMapCandidatePath(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);

        var fullPath = Path.GetFullPath(path);
        Environment.SetEnvironmentVariable(FieldMapPathEnvironmentVariable, fullPath);
        if (!s_explicitFieldMapPaths.Contains(fullPath, StringComparer.Ordinal))
            s_explicitFieldMapPaths.Insert(0, fullPath);
    }

    public static void LoadFieldMapForRegisteredScripts()
    {
        if (s_factoriesById.Count == 0)
            return;

        TryLoadFieldMap();
    }

    public static void SetScriptExecutionOrder(ulong typeId, int order)
    {
        NativeMethods.acacia_script_set_execution_order(
            new ScriptTypeId { Id = typeId },
            order);
    }

    public static void SetScriptRequiredComponents(ulong typeId, ulong[] componentIds)
    {
        unsafe
        {
            fixed (ulong* ptr = componentIds)
            {
                NativeMethods.acacia_script_set_required_components(
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)ptr,
                    componentIds.Length);
            }
        }
    }

    public static void SetScriptDisallowMultiple(ulong typeId, byte disallow)
    {
        NativeMethods.acacia_script_set_disallow_multiple(
            new ScriptTypeId { Id = typeId },
            disallow);
    }

    public static void RegisterDataType(ulong typeId, string name)
    {
        unsafe
        {
            byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
            fixed (byte* ptr = bytes)
            {
                NativeMethods.acacia_data_register_type(typeId, (IntPtr)ptr, bytes.Length);
            }
        }
    }

    public static void RegisterFieldBlob(ulong typeId, uint blobSize, uint blobAlignment)
    {
        NativeMethods.acacia_script_register_field_blob(
            new ScriptTypeId { Id = typeId },
            blobSize,
            blobAlignment);
    }

    public static void SetDynamicField(
        EntityRef entity,
        ulong typeId,
        string fieldName,
        DynamicFieldEncoding encoding,
        byte[] bytes)
    {
        byte[] nameBytes = Encoding.UTF8.GetBytes(fieldName);
        bytes ??= Array.Empty<byte>();
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* dataPtr = bytes)
            {
                var status = NativeMethods.acacia_script_set_dynamic_field(
                    entity.Inner,
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    (byte)encoding,
                    (IntPtr)dataPtr,
                    bytes.Length);
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to set dynamic field '{fieldName}'", status));
            }
        }
    }

    public static bool TryGetDynamicField(
        EntityRef entity,
        ulong typeId,
        string fieldName,
        out DynamicFieldEncoding encoding,
        out byte[] bytes)
    {
        encoding = DynamicFieldEncoding.Binary;
        bytes = Array.Empty<byte>();

        byte[] nameBytes = Encoding.UTF8.GetBytes(fieldName);
        unsafe
        {
            byte rawEncoding = 0;
            int requiredLen = 0;
            fixed (byte* namePtr = nameBytes)
            {
                var status = NativeMethods.acacia_script_get_dynamic_field(
                    entity.Inner,
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    (IntPtr)(&rawEncoding),
                    IntPtr.Zero,
                    0,
                    (IntPtr)(&requiredLen));

                if (status == StatusCode.ComponentNotFound || status == StatusCode.ScriptNotFound)
                    return false;
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to get dynamic field '{fieldName}'", status));

                if (requiredLen < 0)
                    throw new InvalidOperationException($"Invalid dynamic field length for '{fieldName}'.");

                var result = new byte[requiredLen];
                fixed (byte* outPtr = result)
                {
                    status = NativeMethods.acacia_script_get_dynamic_field(
                        entity.Inner,
                        new ScriptTypeId { Id = typeId },
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        (IntPtr)(&rawEncoding),
                        (IntPtr)outPtr,
                        result.Length,
                        (IntPtr)(&requiredLen));
                }

                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to get dynamic field '{fieldName}'", status));

                encoding = (DynamicFieldEncoding)rawEncoding;
                bytes = result;
                return true;
            }
        }
    }

    public static void TryLoadFieldMap()
    {
        if (_fieldMapLoaded)
            return;

#if ACACIA_BROWSER
        if (!LoadFieldMap("field_map.bin"))
            throw new InvalidOperationException("Failed to initialize browser ECS field map.");
        _fieldMapLoaded = true;
        return;
#else
        if (OperatingSystem.IsBrowser())
        {
            if (!LoadFieldMap("field_map.bin"))
                throw new InvalidOperationException("Failed to initialize browser ECS field map.");
            _fieldMapLoaded = true;
            return;
        }

        var candidates = GetFieldMapCandidatePaths();
        foreach (var path in candidates)
        {
            if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
                continue;

            if (!LoadFieldMap(path))
            {
                throw new InvalidOperationException($"Failed to load ECS field map at '{path}'.");
            }

            _fieldMapLoaded = true;
            return;
        }

        throw new FileNotFoundException(
            "ECS field map not found. Run Acacia.FieldScanner and deploy field_map.bin next to the managed assembly.",
            string.Join(Path.PathSeparator, candidates));
#endif
    }

    public static bool LoadFieldMap(string path)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(path);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                return NativeMethods.acacia_field_map_load(
                    (IntPtr)ptr,
                    bytes.Length) == StatusCode.Ok;
            }
        }
    }

    private static string[] GetFieldMapCandidatePaths()
    {
        var paths = new List<string>();
        var editorPlayFieldMap = Environment.GetEnvironmentVariable(FieldMapPathEnvironmentVariable);
        if (!string.IsNullOrWhiteSpace(editorPlayFieldMap))
            paths.Add(editorPlayFieldMap);
        paths.AddRange(s_explicitFieldMapPaths);

        // When the managed library is not co-located with its data files -- on
        // Android the `.so` loads from the read-only nativeLibraryDir while
        // assets are extracted to internal storage -- neither AppContext nor the
        // current directory points at the field map. The runtime exports
        // ACACIA_DATA_DIR at the extracted "data" directory; field_map.bin sits
        // under its sibling "scripts" directory. Probe these first.
        var dataDir = Environment.GetEnvironmentVariable("ACACIA_DATA_DIR");
        if (!string.IsNullOrWhiteSpace(dataDir))
        {
            var trimmed = dataDir.TrimEnd(
                Path.DirectorySeparatorChar,
                Path.AltDirectorySeparatorChar);
            paths.Add(Path.Combine(trimmed, "field_map.bin"));
            var root = Path.GetDirectoryName(trimmed);
            if (!string.IsNullOrWhiteSpace(root))
                paths.Add(Path.Combine(root, "scripts", "field_map.bin"));
        }

        if (!string.IsNullOrWhiteSpace(AppContext.BaseDirectory))
        {
            paths.Add(Path.Combine(AppContext.BaseDirectory, "field_map.bin"));
            // NativeAOT single-file: Assembly.Location is empty, so the
            // assembly-dir probe below yields nothing. The linker stages the
            // C# payload under a "scripts" subdirectory next to the executable,
            // so probe there too.
            paths.Add(Path.Combine(AppContext.BaseDirectory, "scripts", "field_map.bin"));
        }

        var scriptRuntimeAssembly = typeof(ScriptRuntime).Assembly.Location;
        if (!string.IsNullOrWhiteSpace(scriptRuntimeAssembly))
        {
            var assemblyDir = Path.GetDirectoryName(scriptRuntimeAssembly);
            if (!string.IsNullOrWhiteSpace(assemblyDir))
                paths.Add(Path.Combine(assemblyDir, "field_map.bin"));
        }

        string? currentDirectory = null;
        try
        {
            currentDirectory = Environment.CurrentDirectory;
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException || ex is IOException)
        {
            // Some macOS app launch paths expose an unreadable process cwd.
            // This is only a last-resort probe; explicit assembly/data paths
            // above are authoritative for editor play and packaged runtimes.
        }

        if (!string.IsNullOrWhiteSpace(currentDirectory))
        {
            paths.Add(Path.Combine(currentDirectory, "field_map.bin"));
        }

        return paths.Distinct().ToArray();
    }
}
