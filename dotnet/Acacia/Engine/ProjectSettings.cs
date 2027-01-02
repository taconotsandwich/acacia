using System.Diagnostics.CodeAnalysis;
using System.Runtime.Loader;
using System.Text;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Reads the project-wide settings by their data type. Settings are read only: every reader shares one instance, and
/// the compiler refuses a write to it.
/// </summary>
public static class ProjectSettings
{
    private static readonly Lock Gate = new();
    private static readonly Dictionary<string, ClaimRegistration> ClaimsByKey = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, string> KeysByTypeName = new(StringComparer.Ordinal);

    /// <summary>Retrieves the project settings instance of the specified type.</summary>
    /// <typeparam name="T">A settings data type decorated with <see cref="ProjectSettingsAttribute"/>.</typeparam>
    /// <returns>The cached or default settings instance.</returns>
    /// <exception cref="InvalidOperationException">
    /// Thrown if <typeparamref name="T"/> lacks a <see cref="ProjectSettingsAttribute"/>.
    /// </exception>
    public static T Get<T>()
        where T : AcaciaDataAsset, new()
    {
        if (!ProjectSettingsSlot<T>.TryGetAssetId(out var assetId))
            throw new InvalidOperationException("The requested data type is not a registered ProjectSettings type.");

        var cached = DataBridge.GetCached(assetId);
        if (cached is T typed)
            return typed;

        return ProjectSettingsSlot<T>.Default(assetId);
    }

    internal static void RegisterGenerated<T>(string name, string typeName)
        where T : AcaciaDataAsset, new()
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));

        var owner = ResolveGameplayOwner(typeof(T));
        lock (Gate)
        {
            if (ClaimsByKey.TryGetValue(name, out var existing) && existing.DataType != typeof(T))
            {
                throw new InvalidOperationException(
                    $"Project settings key '{name}' is claimed by multiple C# types: "
                        + $"'{existing.TypeName}' ({existing.DataType.FullName}) and "
                        + $"'{typeName}' ({typeof(T).FullName})."
                );
            }
            ClaimsByKey[name] = new ClaimRegistration(name, typeName, typeof(T), owner);
            KeysByTypeName[typeName] = name;
        }
        ProjectSettingsSlot<T>.Register(AssetId.FromStableName($"settings://{name}"));
    }

    internal static bool TryGetClaimKey(string typeName, [MaybeNullWhen(false)] out string key)
    {
        lock (Gate)
            return KeysByTypeName.TryGetValue(typeName, out key);
    }

    internal static bool TryGetClaimTypeName(string key, [MaybeNullWhen(false)] out string typeName)
    {
        lock (Gate)
        {
            if (ClaimsByKey.TryGetValue(key, out var registration))
            {
                typeName = registration.TypeName;
                return true;
            }
            typeName = null;
            return false;
        }
    }

    internal static unsafe void RegisterNativeClaim(string key, string typeName)
    {
        byte[] keyBytes = Encoding.UTF8.GetBytes(key);
        byte[] typeBytes = Encoding.UTF8.GetBytes(typeName);
        fixed (byte* keyPtr = keyBytes)
        fixed (byte* typePtr = typeBytes)
        {
            StatusCode status = NativeMethods.acacia_data_register_project_settings(
                (IntPtr)keyPtr,
                keyBytes.Length,
                (IntPtr)typePtr,
                typeBytes.Length
            );
            if (status != StatusCode.Ok)
            {
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Failed to register project settings '{key}' for '{typeName}'", status)
                );
            }
        }
    }

    internal static void ReleaseGameplayAssembly(AssemblyLoadContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        lock (Gate)
        {
            foreach (
                string key in ClaimsByKey
                    .Where(pair => ReferenceEquals(pair.Value.Owner, context))
                    .Select(static pair => pair.Key)
                    .ToArray()
            )
            {
                if (ClaimsByKey.Remove(key, out var removed))
                    KeysByTypeName.Remove(removed.TypeName);
            }
        }
    }

    internal static void UnregisterForTests<T>(string name, string typeName)
        where T : AcaciaDataAsset, new()
    {
        lock (Gate)
        {
            if (ClaimsByKey.TryGetValue(name, out var existing) && existing.DataType == typeof(T))
                ClaimsByKey.Remove(name);
            if (KeysByTypeName.TryGetValue(typeName, out var mapped) && mapped == name)
                KeysByTypeName.Remove(typeName);
        }
    }

    private static AssemblyLoadContext? ResolveGameplayOwner(Type type)
    {
        AssemblyLoadContext? context = AssemblyLoadContext.GetLoadContext(type.Assembly);
        if (
            context is null
            || ReferenceEquals(context, AssemblyLoadContext.Default)
            || ReferenceEquals(context, AssemblyLoadContext.GetLoadContext(typeof(ProjectSettings).Assembly))
        )
        {
            return null;
        }
        return context;
    }

    private sealed record ClaimRegistration(string Key, string TypeName, Type DataType, AssemblyLoadContext? Owner);

    private static class ProjectSettingsSlot<T>
        where T : AcaciaDataAsset, new()
    {
        private static bool _registered;
        private static AssetId _assetId;
        private static T? _default;

        internal static void Register(AssetId assetId)
        {
            _registered = true;
            _assetId = assetId;
            _default = null;
        }

        internal static T Default(AssetId assetId) => _default ??= new T { Id = assetId };

        internal static bool TryGetAssetId(out AssetId assetId)
        {
            assetId = _assetId;
            return _registered;
        }
    }
}
