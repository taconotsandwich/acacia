using System.ComponentModel;
using System.Text;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Public API consumed by source-generated registration code in user assemblies.
/// Wraps internal P/Invoke calls so user projects never need unsafe blocks or
/// access to internal engine types.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class ScriptRuntime
{
    private static readonly AsyncLocal<bool> EditorPluginContext = new();

    public static bool IsInEditorPluginContext => EditorPluginContext.Value;

    public static IDisposable EnterEditorPluginContext()
    {
        bool previous = EditorPluginContext.Value;
        EditorPluginContext.Value = true;
        return new EditorPluginContextScope(previous);
    }

    private sealed class EditorPluginContextScope(bool previous) : IDisposable
    {
        private bool _disposed;

        public void Dispose()
        {
            if (_disposed)
                return;
            EditorPluginContext.Value = previous;
            _disposed = true;
        }
    }

#if ACACIA_BROWSER
    private const bool BrowserRegistrationBuild = true;
#else
    private const bool BrowserRegistrationBuild = false;
#endif

    public static bool HasNativeRegistrationHost =>
        BrowserRegistrationBuild
        || OperatingSystem.IsBrowser()
        || ScriptHarnessInstalled
        || NativeLibraryResolver.MainProgramHasNativeRegistrationFfi;

    internal static bool HasNativeRegistrationHostForPlatform(
        bool browserBuild,
        bool browserRuntime,
        bool scriptHarnessInstalled,
        bool mainProgramHasNativeRegistrationFfi
    ) => browserBuild || browserRuntime || scriptHarnessInstalled || mainProgramHasNativeRegistrationFfi;

    [ThreadStatic]
    private static bool _scriptHarnessInstalled;

    /// <summary>
    /// Whether this thread holds a script harness world. The engine library that made
    /// the world takes the registrations made on this thread, so the thread has a native
    /// registration host whatever process the test runs in.
    /// </summary>
    internal static bool ScriptHarnessInstalled
    {
        get => _scriptHarnessInstalled;
        set => _scriptHarnessInstalled = value;
    }

    private const string FieldMapPathEnvironmentVariable = "ACACIA_MANAGED_FIELD_MAP_PATH";
    private static bool _fieldMapLoaded;
    private static readonly List<string> ExplicitFieldMapPaths = new();
    private static string? _hostFieldMapPath;

    internal static void ResetFieldMapLoadState()
    {
        _fieldMapLoaded = false;
        _registrationBatchStarted = false;
    }

    internal static void ClearFieldMapCandidatePaths()
    {
        ExplicitFieldMapPaths.Clear();
        System.Environment.SetEnvironmentVariable(FieldMapPathEnvironmentVariable, null);
    }

    /// <summary>
    /// Record the field map the native host staged next to the scripts, as the
    /// UTF-8 bytes it passed to the NativeAOT init: NativeAOT has no
    /// <c>Assembly.Location</c>, and the host knows the staged directory exactly.
    /// A null pointer or an empty path records none. Never throws.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static unsafe void SetHostFieldMapPath(nint path, int length)
    {
        _hostFieldMapPath = path == 0 || length <= 0 ? null : Encoding.UTF8.GetString((byte*)path, length);
    }

    internal static void AddFieldMapCandidatePath(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);

        var fullPath = Path.GetFullPath(path);
        System.Environment.SetEnvironmentVariable(FieldMapPathEnvironmentVariable, fullPath);
        if (!ExplicitFieldMapPaths.Contains(fullPath, StringComparer.Ordinal))
            ExplicitFieldMapPaths.Insert(0, fullPath);
    }

    public static void LoadFieldMapForRegisteredScripts()
    {
        if (!_registrationBatchStarted && FactoriesById.Count == 0)
            return;

        TryLoadFieldMap();
    }

    public static void CommitScriptRegistration()
    {
        if (!_registrationBatchStarted && FactoriesById.Count == 0)
            return;

        var status = NativeMethods.acacia_script_registration_commit();
        if (status == StatusCode.Ok)
            ZoneDeclarations.Complete(committedByHost: true);
        else
            ZoneDeclarations.Abort();
        _registrationBatchStarted = false;
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to commit script registration against installed ECS metadata", status)
            );
        }
        _fieldMapLoaded = true;
    }

    public static void TryLoadFieldMap()
    {
        if (_fieldMapLoaded)
            return;

#if ACACIA_BROWSER
        CommitBrowserRegistrationOrThrow();
        _fieldMapLoaded = true;
        return;
#else
        if (OperatingSystem.IsBrowser())
        {
            CommitBrowserRegistrationOrThrow();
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
        ZoneDeclarations.Abort();
        throw new FileNotFoundException(
            "Paired ECS script metadata not found. Rebuild with the current Acacia Weaver and deploy field_map.bin "
                + "with behavior_manifest.json next to the managed assembly.",
            string.Join(Path.PathSeparator, candidates)
        );
#endif
    }

    public static bool LoadFieldMap(string path) => LoadFieldMapStatus(path, out _) == StatusCode.Ok;

    private static void LoadFieldMapOrThrow(string path, string operation)
    {
        var status = LoadFieldMapStatus(path, out string? detail);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(operation, status, detail));
    }

    private static void CommitBrowserRegistrationOrThrow()
    {
        var status = NativeMethods.acacia_script_registration_commit();
        string? detail = status == StatusCode.Ok ? null : NativeErrors.TakeLastError();
        if (status == StatusCode.Ok)
            ZoneDeclarations.Complete(committedByHost: true);
        else
            ZoneDeclarations.Abort();
        _registrationBatchStarted = false;
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to commit browser ECS script registrations", status, detail)
            );
        }
    }

    private static StatusCode LoadFieldMapStatus(string path, out string? detail)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(path);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_script_field_map_load((IntPtr)ptr, bytes.Length);
                detail = status == StatusCode.Ok ? null : NativeErrors.TakeLastError();
                if (status == StatusCode.Ok)
                    ZoneDeclarations.Complete(committedByHost: true);
                else
                    ZoneDeclarations.Abort();
                _registrationBatchStarted = false;
                return status;
            }
        }
    }

    private static string[] GetFieldMapCandidatePaths()
    {
        var paths = new List<string>();
        var editorPlayFieldMap = System.Environment.GetEnvironmentVariable(FieldMapPathEnvironmentVariable);
        if (!string.IsNullOrWhiteSpace(editorPlayFieldMap))
            paths.Add(editorPlayFieldMap);
        // The NativeAOT host passes the staged path at init. It is the only way
        // to find the field map when the managed library is not co-located with
        // it: the Android `.so` loads from the read-only nativeLibraryDir, and a
        // macOS .app stages scripts away from AppContext.BaseDirectory.
        if (!string.IsNullOrWhiteSpace(_hostFieldMapPath))
            paths.Add(_hostFieldMapPath);
        paths.AddRange(ExplicitFieldMapPaths);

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
            currentDirectory = System.Environment.CurrentDirectory;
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

    public static void SetScriptExecutionOrder(ulong typeId, int order)
    {
        StatusCode status = NativeMethods.acacia_script_set_execution_order(new ScriptTypeId { Id = typeId }, order);
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(
                NativeErrors.Describe($"Failed to set the execution order of script 0x{typeId:X16}", status)
            );
        }
    }

    public static void SetScriptRequiredComponents(ulong typeId, ulong[] componentIds)
    {
        unsafe
        {
            fixed (ulong* ptr = componentIds)
            {
                StatusCode status = NativeMethods.acacia_script_set_required_components(
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)ptr,
                    componentIds.Length
                );
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to set the scripts script 0x{typeId:X16} requires", status)
                    );
                }
            }
        }
    }

    /// <summary>
    /// Set the native components, by descriptor key, a script type requires.
    /// </summary>
    public static void SetScriptRequiredNativeComponents(ulong typeId, string[] descriptorKeys)
    {
        ArgumentNullException.ThrowIfNull(descriptorKeys);
        byte[] bytes = Encoding.UTF8.GetBytes(string.Join('\n', descriptorKeys));
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                StatusCode status = NativeMethods.acacia_script_set_required_native_components(
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)ptr,
                    bytes.Length
                );
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"Failed to set the native components script 0x{typeId:X16} requires",
                            status
                        )
                    );
                }
            }
        }
    }

    public static void SetScriptLifecycleDescriptor(
        ulong typeId,
        ushort callbackBit,
        byte accessMode,
        ulong[] readKeys,
        ulong[] writeKeys
    )
    {
        if (!_registrationBatchStarted)
        {
            throw new InvalidOperationException(
                "ScriptRuntime.BeginScriptRegistration must run before lifecycle descriptors."
            );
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
                    writeKeys.Length / 2
                );
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"Failed to register lifecycle descriptor for script 0x{typeId:X16}",
                            status
                        )
                    );
                }
            }
        }
    }

    internal static void ValidateScriptLifecycleDescriptor(
        ulong typeId,
        ushort callbackBit,
        byte accessMode,
        ulong[] readKeys,
        ulong[] writeKeys
    )
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId));
        if (callbackBit == 0 || (callbackBit & (callbackBit - 1)) != 0)
            throw new ArgumentOutOfRangeException(nameof(callbackBit));
        if (
            accessMode
            is not (byte)ScriptLifecycleAccessMode.WorldExclusive
                and not (byte)ScriptLifecycleAccessMode.Declared
        )
        {
            throw new ArgumentOutOfRangeException(nameof(accessMode));
        }
        ArgumentNullException.ThrowIfNull(readKeys);
        ArgumentNullException.ThrowIfNull(writeKeys);
        if ((readKeys.Length & 1) != 0)
            throw new ArgumentException("Logical read keys must contain domain/value pairs.", nameof(readKeys));
        if ((writeKeys.Length & 1) != 0)
            throw new ArgumentException("Logical write keys must contain domain/value pairs.", nameof(writeKeys));
        if (
            accessMode == (byte)ScriptLifecycleAccessMode.WorldExclusive
            && (readKeys.Length != 0 || writeKeys.Length != 0)
        )
        {
            throw new ArgumentException("World-exclusive lifecycle descriptors cannot declare logical access keys.");
        }
        if (accessMode == (byte)ScriptLifecycleAccessMode.Declared && readKeys.Length == 0 && writeKeys.Length == 0)
        {
            throw new ArgumentException("Declared lifecycle descriptors require at least one logical access key.");
        }
    }

    public static void RegisterDataType(ulong typeId, string name)
    {
        unsafe
        {
            byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
            fixed (byte* ptr = bytes)
            {
                StatusCode status = NativeMethods.acacia_data_register_type(typeId, (IntPtr)ptr, bytes.Length);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to register data type '{name}' (0x{typeId:X16})", status)
                    );
                }
            }
        }
        if (ProjectSettings.TryGetClaimKey(name, out string? settingsKey))
            ProjectSettings.RegisterNativeClaim(settingsKey, name);
    }

    private static readonly Dictionary<string, ScriptMethodTable> MethodTablesByFullName = new(StringComparer.Ordinal);

    // A null value marks a simple name two script types share; only their full names resolve.
    private static readonly Dictionary<string, ScriptMethodTable?> MethodTablesBySimpleName = new(
        StringComparer.Ordinal
    );

    private sealed class ScriptMethodTable<T>(string fullName, Func<string, Action<T>?> methods)
        : ScriptMethodTable(fullName)
        where T : AcaciaScript
    {
        internal override bool HasMethod(string method) => methods(method) is not null;

        internal override AcaciaScript? Find(Node node) => node.Get<T>();

        internal override void Invoke(AcaciaScript script, string method)
        {
            Action<T> call = methods(method)
                ?? throw new InvalidOperationException($"Script '{FullName}' has no method '{method}'.");
            call((T)script);
        }
    }

    public static void RegisterScriptMethods<T>(string name, string fullName, Func<string, Action<T>?> methods)
        where T : AcaciaScript
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentException.ThrowIfNullOrWhiteSpace(fullName);
        ArgumentNullException.ThrowIfNull(methods);

        var table = new ScriptMethodTable<T>(fullName, methods);
        MethodTablesByFullName[fullName] = table;
        MethodTablesBySimpleName[name] =
            MethodTablesBySimpleName.TryGetValue(name, out ScriptMethodTable? existing)
            && existing?.FullName != fullName
                ? null
                : table;
    }

    /// <summary>
    /// Match <paramref name="typeName"/> against the full names, then the simple names.
    /// <paramref name="table"/> is set for <see cref="ScriptMethodMatch.FullName"/> and
    /// <see cref="ScriptMethodMatch.SimpleName"/> only.
    /// </summary>
    internal static ScriptMethodMatch MatchScriptMethods(string typeName, out ScriptMethodTable? table)
    {
        if (MethodTablesByFullName.TryGetValue(typeName, out table))
            return ScriptMethodMatch.FullName;
        if (!MethodTablesBySimpleName.TryGetValue(typeName, out table))
            return ScriptMethodMatch.None;
        return table is null ? ScriptMethodMatch.SharedSimpleName : ScriptMethodMatch.SimpleName;
    }

    /// <summary>The table registered under a full name, else under an unshared simple name.</summary>
    internal static ScriptMethodTable? FindScriptMethods(string typeName)
    {
        MatchScriptMethods(typeName, out ScriptMethodTable? table);
        return table;
    }

    private static void ClearScriptMethods()
    {
        MethodTablesByFullName.Clear();
        MethodTablesBySimpleName.Clear();
    }

    private static bool _registrationBatchStarted;
    private static readonly Dictionary<ulong, ManagedScriptFactory> FactoriesById = new();
    private static readonly Dictionary<string, ManagedScriptFactory> FactoriesByName = new(StringComparer.Ordinal);
    private static readonly Dictionary<Type, ulong> TypeIdsByManagedType = new();

    private sealed class ManagedScriptFactory
    {
        internal ManagedScriptFactory(
            ulong typeId,
            ulong layoutFingerprint,
            string name,
            ushort callbackMask,
            Func<AcaciaScript> create
        )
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
        internal ushort CallbackMask { get; }
        internal Func<AcaciaScript> Create { get; }
    }

    public static void BeginScriptRegistration()
    {
        PrepareScriptRegistrationState();
        if (!HasNativeRegistrationHost)
            return;

        var status = NativeMethods.acacia_script_registration_begin();
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(NativeErrors.Describe("Failed to begin script registration", status));
        }
        _registrationBatchStarted = true;
        ZoneDeclarations.Begin();
    }

    /// <summary>
    /// Register the engine's own scripts, such as <c>TimelinePlayer</c> and the cameras,
    /// with the native host and as managed factories. A game's generated bootstrap calls
    /// this beside its own registration, because the engine's generated registration is
    /// internal to the engine. The engine is built with the packages its project uses,
    /// so these are the engine scripts that project can put in a scene.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void RegisterEngineScripts() => ScriptRegistration.RegisterAll();

    /// <summary>
    /// Register the managed factories of the engine's own scripts, for a run with no
    /// native registration host.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void RegisterEngineScriptFactories() => ScriptRegistration.RegisterManagedFactories();

    /// <summary>Register the serializer that carries the engine's own scripts across a reload.</summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void RegisterEngineScriptSerializers() => GeneratedScriptSerializer.Register();

    internal static void PrepareScriptRegistrationState()
    {
        _fieldMapLoaded = false;
        _registrationBatchStarted = false;
    }

    public static void RegisterScript(ulong typeId, ulong layoutFingerprint, string name, ushort callbackMask)
    {
        if (!_registrationBatchStarted)
        {
            throw new InvalidOperationException(
                "ScriptRuntime.BeginScriptRegistration must run before native script registrations."
            );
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
                    callbackMask
                );
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to register script '{name}'", status)
                    );
                }
            }
        }
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        RegisterNativeNetworkMetadata(typeId);
#endif
    }

    public static void RegisterScriptFactory(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        ushort callbackMask,
        Func<AcaciaScript> create
    )
    {
        RegisterScript(typeId, layoutFingerprint, name, callbackMask);
        RegisterManagedScriptFactory(typeId, layoutFingerprint, name, callbackMask, create);
    }

    public static void RegisterManagedScriptFactory(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        ushort callbackMask,
        Func<AcaciaScript> create
    )
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId));
        if (layoutFingerprint == 0)
            throw new ArgumentOutOfRangeException(nameof(layoutFingerprint));
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(create);
        if (
            FactoriesById.TryGetValue(typeId, out var existingById)
            && existingById.LayoutFingerprint != layoutFingerprint
        )
        {
            throw new InvalidOperationException(
                $"Managed script type 0x{typeId:X16} was registered with conflicting layout fingerprints "
                    + $"0x{existingById.LayoutFingerprint:X16} and 0x{layoutFingerprint:X16}."
            );
        }
        if (
            FactoriesByName.TryGetValue(name, out var existingByName)
            && (existingByName.TypeId != typeId || existingByName.LayoutFingerprint != layoutFingerprint)
        )
        {
            throw new InvalidOperationException(
                $"Managed script name '{name}' was registered with conflicting type/layout identity."
            );
        }

        var factory = new ManagedScriptFactory(typeId, layoutFingerprint, name, callbackMask, create);
        FactoriesById[typeId] = factory;
        FactoriesByName[name] = factory;
    }

    public static void RegisterManagedScriptFactory<T>(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        ushort callbackMask,
        Func<T> create
    )
        where T : AcaciaScript
    {
        TypeIdsByManagedType[typeof(T)] = typeId;
        Func<AcaciaScript> factory = create;
        RegisterManagedScriptFactory(typeId, layoutFingerprint, name, callbackMask, factory);
    }

    internal static bool TryCreateScriptByName(
        string name,
        out ulong typeId,
        out ushort callbackMask,
        out AcaciaScript? instance
    )
    {
        if (FactoriesByName.TryGetValue(name, out var factory))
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
        if (TypeIdsByManagedType.TryGetValue(instance.GetType(), out typeId))
            return true;

        if (
            ScriptSerializer.TryGetGeneratedTypeName(instance, out string? typeName)
            && FactoriesByName.TryGetValue(typeName!, out var factory)
        )
        {
            typeId = factory.TypeId;
            return true;
        }

        typeId = 0;
        return false;
    }

    internal static bool TryGetRegisteredScriptTypeId<T>(out ulong typeId)
    {
        return TypeIdsByManagedType.TryGetValue(typeof(T), out typeId);
    }

    internal static void ClearManagedScriptFactories()
    {
        ZoneDeclarations.Abort();
        FactoriesById.Clear();
        FactoriesByName.Clear();
        TypeIdsByManagedType.Clear();
        ClearScriptMethods();
        _registrationBatchStarted = false;
    }
}
