using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

namespace Acacia.Engine;

public static partial class ScriptRuntime
{
    private const string FieldMapPathEnvironmentVariable = "ACACIA_MANAGED_FIELD_MAP_PATH";
    private static bool _fieldMapLoaded;
    private static readonly List<string> s_explicitFieldMapPaths = new();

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

    public static void CommitScriptRegistration()
    {
        if (!_registrationBatchStarted && s_factoriesById.Count == 0)
            return;

        var status = NativeMethods.acacia_script_registration_commit();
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
