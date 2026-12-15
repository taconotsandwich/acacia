using System.ComponentModel;
using System.Text;

namespace Acacia.Engine;

public static partial class ScriptRuntime
{
    private const string FieldMapPathEnvironmentVariable = "ACACIA_MANAGED_FIELD_MAP_PATH";
    private static bool _fieldMapLoaded;
    private static readonly List<string> s_explicitFieldMapPaths = new();
    private static string? s_hostFieldMapPath;

    internal static void ResetFieldMapLoadState()
    {
        _fieldMapLoaded = false;
        _registrationBatchStarted = false;
    }

    internal static void ClearFieldMapCandidatePaths()
    {
        s_explicitFieldMapPaths.Clear();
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
        s_hostFieldMapPath = path == 0 || length <= 0
            ? null
            : Encoding.UTF8.GetString((byte*)path, length);
    }

    internal static void AddFieldMapCandidatePath(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);

        var fullPath = Path.GetFullPath(path);
        System.Environment.SetEnvironmentVariable(FieldMapPathEnvironmentVariable, fullPath);
        if (!s_explicitFieldMapPaths.Contains(fullPath, StringComparer.Ordinal))
            s_explicitFieldMapPaths.Insert(0, fullPath);
    }

    public static void LoadFieldMapForRegisteredScripts()
    {
        if (!_registrationBatchStarted && s_factoriesById.Count == 0)
            return;

        TryLoadFieldMap();
    }

    public static void CommitScriptRegistration()
    {
        if (!_registrationBatchStarted && s_factoriesById.Count == 0)
            return;

        var status = NativeMethods.acacia_script_registration_commit();
        if (status == StatusCode.Ok) Zones.ZoneDeclarations.Complete(committedByHost: true);
        else Zones.ZoneDeclarations.Abort();
        _registrationBatchStarted = false;
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(
                NativeErrors.Describe(
                    "Failed to commit script registration against installed ECS metadata",
                    status));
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
        Zones.ZoneDeclarations.Abort();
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

    private static void CommitBrowserRegistrationOrThrow()
    {
        var status = NativeMethods.acacia_script_registration_commit();
        if (status == StatusCode.Ok) Zones.ZoneDeclarations.Complete(committedByHost: true);
        else Zones.ZoneDeclarations.Abort();
        _registrationBatchStarted = false;
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(
                NativeErrors.Describe(
                    "Failed to commit browser ECS script registrations",
                    status));
        }
    }

    private static StatusCode LoadFieldMapStatus(string path)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(path);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_script_field_map_load(
                    (IntPtr)ptr,
                    bytes.Length);
                if (status == StatusCode.Ok) Zones.ZoneDeclarations.Complete(committedByHost: true);
                else Zones.ZoneDeclarations.Abort();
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
        if (!string.IsNullOrWhiteSpace(s_hostFieldMapPath))
            paths.Add(s_hostFieldMapPath);
        paths.AddRange(s_explicitFieldMapPaths);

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
}
