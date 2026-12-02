using System.ComponentModel;
using System.Text;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public static partial class ScriptRuntime
{
    private static bool _registrationBatchStarted;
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
            ushort callbackMask,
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
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to begin script registration", status));
        }
        _registrationBatchStarted = true;
        Zones.ZoneDeclarations.Begin();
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

    public static void RegisterScript(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        ushort callbackMask)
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
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
        RegisterNativeNetworkMetadata(typeId);
#endif
    }

    public static void RegisterScriptFactory(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        ushort callbackMask,
        Func<AcaciaScript> create)
    {
        RegisterScript(typeId, layoutFingerprint, name, callbackMask);
        RegisterManagedScriptFactory(typeId, layoutFingerprint, name, callbackMask, create);
    }

    public static void RegisterManagedScriptFactory(
        ulong typeId,
        ulong layoutFingerprint,
        string name,
        ushort callbackMask,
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
        ushort callbackMask,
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
        out ushort callbackMask,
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
        Zones.ZoneDeclarations.Abort();
        s_factoriesById.Clear();
        s_factoriesByName.Clear();
        s_typeIdsByManagedType.Clear();
        ClearScriptMethods();
        _registrationBatchStarted = false;
    }
}
