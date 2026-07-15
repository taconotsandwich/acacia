using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Text;

namespace Acacia.Engine;

internal enum ScriptLifecycleAccessMode : byte
{
    WorldExclusive = 0,
    Declared = 1,
}

/// <summary>
/// Public API consumed by source-generated registration code in user assemblies.
/// Wraps internal P/Invoke calls so user projects never need unsafe blocks or
/// access to internal engine types.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class ScriptRuntime
{
    private const string FieldMapPathEnvironmentVariable = "ACACIA_MANAGED_FIELD_MAP_PATH";
#if ACACIA_BROWSER
    private const bool BrowserRegistrationBuild = true;
#else
    private const bool BrowserRegistrationBuild = false;
#endif

    private static bool _fieldMapLoaded;
    private static bool _registrationBatchStarted;
    private static readonly List<string> s_explicitFieldMapPaths = new();
    private static readonly Dictionary<ulong, ManagedScriptFactory> s_factoriesById = new();
    private static readonly Dictionary<string, ManagedScriptFactory> s_factoriesByName =
        new(StringComparer.Ordinal);
    private static readonly Dictionary<Type, ulong> s_typeIdsByManagedType = new();

    private sealed class ManagedScriptFactory
    {
        internal ManagedScriptFactory(
            ulong typeId,
            ulong layoutFingerprint,
            string name,
            byte callbackMask,
            Func<AcaciaScript> create)
        {
            TypeId = typeId;
            LayoutFingerprint = layoutFingerprint;
            Name = name;
            CallbackMask = callbackMask;
            Create = create;
        }

        internal ulong TypeId { get; }
        internal ulong LayoutFingerprint { get; }
        internal string Name { get; }
        internal byte CallbackMask { get; }
        internal Func<AcaciaScript> Create { get; }
    }

    public static bool HasNativeRegistrationHost =>
        BrowserRegistrationBuild ||
        OperatingSystem.IsBrowser() ||
        NativeLibraryResolver.MainProgramHasNativeRegistrationFfi;

    internal static bool HasNativeRegistrationHostForPlatform(
        bool browserBuild,
        bool browserRuntime,
        bool mainProgramHasNativeRegistrationFfi) =>
        browserBuild || browserRuntime || mainProgramHasNativeRegistrationFfi;

    public static void BeginScriptRegistration()
    {
        PrepareScriptRegistrationState();
        if (!HasNativeRegistrationHost)
            return;

        var status = NativeMethods.acacia_script_registration_begin();
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to begin script registration", status));
        }
        _registrationBatchStarted = true;
    }

    internal static void PrepareScriptRegistrationState()
    {
        _fieldMapLoaded = false;
        _registrationBatchStarted = false;
    }

    public static void RegisterScript(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        byte callbackMask)
    {
        if (!_registrationBatchStarted)
        {
            throw new InvalidOperationException(
                "ScriptRuntime.BeginScriptRegistration must run before native script registrations.");
        }
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId));
        if (layoutFingerprint == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutFingerprint));
        ArgumentException.ThrowIfNullOrWhiteSpace(name);

        unsafe
        {
            byte[] bytes = Encoding.UTF8.GetBytes(name);
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_script_register_type(
                    new ScriptTypeId { Id = typeId },
                    layoutFingerprint,
                    (IntPtr)ptr,
                    bytes.Length,
                    callbackMask);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to register script '{name}'", status));
                }
            }
        }
    }

    public static void RegisterScriptFactory(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        byte callbackMask,
        Func<AcaciaScript> create)
    {
        RegisterScript(typeId, layoutFingerprint, name, callbackMask);
        RegisterManagedScriptFactory(typeId, layoutFingerprint, name, callbackMask, create);
    }

    public static void RegisterManagedScriptFactory(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        byte callbackMask,
        Func<AcaciaScript> create)
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId));
        if (layoutFingerprint == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutFingerprint));
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(create);
        if (s_factoriesById.TryGetValue(typeId, out var existingById) &&
            existingById.LayoutFingerprint != layoutFingerprint)
        {
            throw new InvalidOperationException(
                $"Managed script type 0x{typeId:X16} was registered with conflicting layout fingerprints " +
                $"0x{existingById.LayoutFingerprint:X16} and 0x{layoutFingerprint:X16}.");
        }
        if (s_factoriesByName.TryGetValue(name, out var existingByName) &&
            (existingByName.TypeId != typeId ||
             existingByName.LayoutFingerprint != layoutFingerprint))
        {
            throw new InvalidOperationException(
                $"Managed script name '{name}' was registered with conflicting type/layout identity.");
        }

        var factory = new ManagedScriptFactory(
            typeId,
            layoutFingerprint,
            name,
            callbackMask,
            create);
        s_factoriesById[typeId] = factory;
        s_factoriesByName[name] = factory;
    }

    public static void RegisterManagedScriptFactory<T>(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        byte callbackMask,
        Func<T> create)
        where T : AcaciaScript
    {
        s_typeIdsByManagedType[typeof(T)] = typeId;
        Func<AcaciaScript> factory = create;
        RegisterManagedScriptFactory(
            typeId,
            layoutFingerprint,
            name,
            callbackMask,
            factory);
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

        if (ScriptSerializer.TryGetGeneratedTypeName(instance, out string? typeName) &&
            s_factoriesByName.TryGetValue(typeName!, out var factory))
        {
            typeId = factory.TypeId;
            return true;
        }

        typeId = 0;
        return false;
    }

    internal static bool TryGetRegisteredScriptTypeId<T>(out ulong typeId)
    {
        return s_typeIdsByManagedType.TryGetValue(typeof(T), out typeId);
    }

    internal static void ClearManagedScriptFactories()
    {
        s_factoriesById.Clear();
        s_factoriesByName.Clear();
        s_typeIdsByManagedType.Clear();
        _registrationBatchStarted = false;
    }

    internal static void ResetFieldMapLoadState()
    {
        _fieldMapLoaded = false;
        _registrationBatchStarted = false;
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
        if (!_registrationBatchStarted && s_factoriesById.Count == 0)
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

    public static void SetScriptLifecycleDescriptor(
        ulong typeId,
        byte callbackBit,
        byte accessMode,
        ulong[] readKeys,
        ulong[] writeKeys)
    {
        if (!_registrationBatchStarted)
        {
            throw new InvalidOperationException(
                "ScriptRuntime.BeginScriptRegistration must run before lifecycle descriptors.");
        }
        ValidateScriptLifecycleDescriptor(typeId, callbackBit, accessMode, readKeys, writeKeys);

        unsafe
        {
            fixed (ulong* readPtr = readKeys)
            fixed (ulong* writePtr = writeKeys)
            {
                StatusCode status = NativeMethods.acacia_script_set_lifecycle_descriptor(
                    new ScriptTypeId { Id = typeId },
                    callbackBit,
                    accessMode,
                    (IntPtr)readPtr,
                    readKeys.Length / 2,
                    (IntPtr)writePtr,
                    writeKeys.Length / 2);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"Failed to register lifecycle descriptor for script 0x{typeId:X16}",
                            status));
                }
            }
        }
    }

    internal static void ValidateScriptLifecycleDescriptor(
        ulong typeId,
        byte callbackBit,
        byte accessMode,
        ulong[] readKeys,
        ulong[] writeKeys)
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId));
        if (callbackBit == 0 || (callbackBit & (callbackBit - 1)) != 0)
            throw new ArgumentOutOfRangeException(nameof(callbackBit));
        if (accessMode is not (byte)ScriptLifecycleAccessMode.WorldExclusive and
            not (byte)ScriptLifecycleAccessMode.Declared)
        {
            throw new ArgumentOutOfRangeException(nameof(accessMode));
        }
        ArgumentNullException.ThrowIfNull(readKeys);
        ArgumentNullException.ThrowIfNull(writeKeys);
        if ((readKeys.Length & 1) != 0)
            throw new ArgumentException("Logical read keys must contain domain/value pairs.", nameof(readKeys));
        if ((writeKeys.Length & 1) != 0)
            throw new ArgumentException("Logical write keys must contain domain/value pairs.", nameof(writeKeys));
        if (accessMode == (byte)ScriptLifecycleAccessMode.WorldExclusive &&
            (readKeys.Length != 0 || writeKeys.Length != 0))
        {
            throw new ArgumentException(
                "World-exclusive lifecycle descriptors cannot declare logical access keys.");
        }
        if (accessMode == (byte)ScriptLifecycleAccessMode.Declared &&
            readKeys.Length == 0 && writeKeys.Length == 0)
        {
            throw new ArgumentException(
                "Declared lifecycle descriptors require at least one logical access key.");
        }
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

    public static void TryLoadFieldMap()
    {
        if (_fieldMapLoaded)
            return;

#if ACACIA_BROWSER
        LoadFieldMapOrThrow("field_map.bin", "Failed to initialize browser ECS field map");
        _fieldMapLoaded = true;
        return;
#else
        if (OperatingSystem.IsBrowser())
        {
            LoadFieldMapOrThrow("field_map.bin", "Failed to initialize browser ECS field map");
            _fieldMapLoaded = true;
            return;
        }

        var candidates = GetFieldMapCandidatePaths();
        foreach (var path in candidates)
        {
            if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
                continue;

            LoadFieldMapOrThrow(path, $"Failed to load ECS field map at '{path}'");

            _fieldMapLoaded = true;
            return;
        }

        _registrationBatchStarted = false;
        throw new FileNotFoundException(
            "Paired ECS script metadata not found. Rebuild with the current Acacia Weaver and deploy field_map.bin with behavior_manifest.json next to the managed assembly.",
            string.Join(Path.PathSeparator, candidates));
#endif
    }

    public static bool LoadFieldMap(string path)
        => LoadFieldMapStatus(path) == StatusCode.Ok;

    private static void LoadFieldMapOrThrow(string path, string operation)
    {
        var status = LoadFieldMapStatus(path);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(operation, status));
    }

    private static StatusCode LoadFieldMapStatus(string path)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(path);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_field_map_load(
                    (IntPtr)ptr,
                    bytes.Length);
                _registrationBatchStarted = false;
                return status;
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
