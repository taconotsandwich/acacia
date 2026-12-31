using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Shared;

namespace Acacia.Testing;

// The harness against a native engine library.
public sealed partial class ScriptHarness
{
    private const string TestRuntimeLibrarySetting = "Acacia.Testing.TestRuntimeLibrary";

    private readonly object _gate = new();
    private readonly Dictionary<ulong, AttachedScript> _scripts = new();
    private readonly HashSet<AssetId> _cachedSettings = new();
    private readonly List<Exception> _faults = new();
    private ulong _handle;

    /// <summary>
    /// A world built as a game's world is, with every package the engine library enables
    /// installed and no node yet, and the scripts and data types of the game this process
    /// loaded registered as the engine registers them when it loads the game.
    /// </summary>
    /// <exception cref="InvalidOperationException">The game's registration failed.</exception>
    public unsafe ScriptHarness()
    {
        if (AppContext.GetData(TestRuntimeLibrarySetting) is string { Length: > 0 } testRuntime)
            NativeLibraryResolver.RegisterPluginLibrary("acacia_ffi", testRuntime);
        delegate* unmanaged<nint, uint, uint> dispatch = &ScriptBridge.DispatchPacket;
        _handle = NativeMethods.acacia_script_harness_install((nint)dispatch);
        if (_handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("The script harness world did not install."));
        ScriptRuntime.ScriptHarnessInstalled = true;
        ScriptBridge.CallbackFaultContained += OnCallbackFault;
        try
        {
            foreach (var game in RuntimeBootstrap.LoadedGames())
                RuntimeBootstrap.Run(game);
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    /// <summary>A new node with no transform.</summary>
    public Node Spawn()
    {
        ThrowIfDisposed();
        return World.CreateNode(NodeDimension.General);
    }

    /// <summary>
    /// Replace the settings resource whose settings key is <paramref name="name"/>, such as
    /// <c>tags</c>, with one read from <paramref name="fields"/>, as a game reads that settings
    /// file. The resources a test inserts are the settings the world's packages register.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// No package registers <paramref name="name"/>, or its settings refuse <paramref name="fields"/>.
    /// </exception>
    public unsafe void InsertResource(string name, IReadOnlyDictionary<string, object> fields)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(fields);
        ulong handle = Handle;
        byte[] key = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        byte[] table = BinaryValueWriter.EncodeTable(fields);
        fixed (byte* keyPtr = key)
        fixed (byte* tablePtr = table)
        {
            Finish(
                NativeMethods.acacia_script_harness_insert_resource(
                    handle,
                    (IntPtr)keyPtr,
                    key.Length,
                    (IntPtr)tablePtr,
                    table.Length
                ),
                nameof(InsertResource)
            );
        }

        if (ProjectSettings.TryGetClaimTypeName(name, out string? csTypeName))
        {
            var managedTable = new Dictionary<string, object>(fields.Count + 1, StringComparer.Ordinal);
            foreach (KeyValuePair<string, object> entry in fields)
                managedTable[entry.Key] = entry.Value;
            managedTable["type"] = csTypeName;
            byte[] payload = BinaryValueWriter.EncodeTable(managedTable);
            AssetId assetId = AssetId.FromStableName($"settings://{name}");
            try
            {
                int rc = DataBridge.CacheDataAsset(assetId, payload);
                if (rc != 0)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"ScriptHarness.InsertResource failed for '{name}'")
                    );
                }
            }
            catch (Exception error) when (error is not InvalidOperationException)
            {
                throw new InvalidOperationException(
                    $"ScriptHarness.InsertResource failed for '{name}': {error.Message}",
                    error
                );
            }
            lock (_gate)
                _cachedSettings.Add(assetId);
        }
    }

    /// <summary>
    /// Attach <paramref name="script"/> to <paramref name="node"/> the way the engine attaches
    /// a script it creates: <c>Awake</c> and <c>OnEnable</c> run before this returns. The test
    /// keeps <paramref name="script"/>, so it reads the script's state between passes.
    /// </summary>
    /// <exception cref="ArgumentException">The script's type is not registered with the engine.</exception>
    public void Attach<T>(Node node, T script)
        where T : AcaciaScript
    {
        ArgumentNullException.ThrowIfNull(node);
        ArgumentNullException.ThrowIfNull(script);
        ThrowIfDisposed();
        if (!ScriptRuntime.TryGetScriptTypeId(script, out ulong typeId))
            throw new ArgumentException($"`{script.GetType().FullName}` is not a registered script.", nameof(script));

        ulong gcHandle = MarshalHelper.Alloc(script);
        lock (_gate)
            _scripts[gcHandle] = new AttachedScript(script, node);
        StatusCode status = NativeMethods.acacia_script_attach(
            node.Inner,
            new ScriptTypeId { Id = typeId },
            new GCHandle { Handle = gcHandle }
        );
        if (status != StatusCode.Ok)
        {
            lock (_gate)
                _scripts.Remove(gcHandle);
            MarshalHelper.Free(gcHandle);
        }
        Finish(status, nameof(Attach));
    }

    /// <summary>Set the frame delta, in seconds, that later <see cref="Update"/> calls advance by.</summary>
    public void SetDeltaTime(float deltaTime) =>
        Finish(NativeMethods.acacia_script_harness_set_delta_time(Handle, deltaTime), nameof(SetDeltaTime));

    /// <summary>Set the unscaled frame delta, in seconds, that later <see cref="Update"/> calls advance by.</summary>
    public void SetUnscaledDeltaTime(float unscaledDeltaTime) =>
        Finish(
            NativeMethods.acacia_script_harness_set_unscaled_delta_time(Handle, unscaledDeltaTime),
            nameof(SetUnscaledDeltaTime)
        );

    /// <summary>
    /// Set the positive fixed timestep, in seconds, that later <see cref="FixedUpdate"/> calls advance by.
    /// </summary>
    public void SetFixedDeltaTime(float fixedDeltaTime) =>
        Finish(
            NativeMethods.acacia_script_harness_set_fixed_delta_time(Handle, fixedDeltaTime),
            nameof(SetFixedDeltaTime)
        );

    /// <summary>
    /// Advance the frame clock by the delta time, then run the update pass: enable and
    /// disable transitions, <c>Start</c> for scripts that have not started, and <c>Update</c>.
    /// </summary>
    public void Update() => Finish(NativeMethods.acacia_script_harness_update(Handle), nameof(Update));

    /// <summary>
    /// Advance the fixed clock by the fixed delta time, then run <c>FixedUpdate</c> on started scripts.
    /// </summary>
    public void FixedUpdate() => Finish(NativeMethods.acacia_script_harness_fixed_update(Handle), nameof(FixedUpdate));

    /// <summary>Run <c>LateUpdate</c> on started scripts.</summary>
    public void LateUpdate() => Finish(NativeMethods.acacia_script_harness_late_update(Handle), nameof(LateUpdate));

    /// <summary>Run <c>OnApplicationQuit</c> on started scripts.</summary>
    public void OnApplicationQuit() => Signal(nameof(IOnApplicationQuit), nameof(OnApplicationQuit));

    /// <summary>Run <c>OnApplicationFocusGained</c> on started scripts.</summary>
    public void OnApplicationFocusGained() =>
        Signal(nameof(IOnApplicationFocusGained), nameof(OnApplicationFocusGained));

    /// <summary>Run <c>OnApplicationFocusLost</c> on started scripts.</summary>
    public void OnApplicationFocusLost() => Signal(nameof(IOnApplicationFocusLost), nameof(OnApplicationFocusLost));

    /// <summary>Run <c>OnApplicationSuspended</c> on started scripts.</summary>
    public void OnApplicationSuspended() => Signal(nameof(IOnApplicationSuspended), nameof(OnApplicationSuspended));

    /// <summary>Run <c>OnApplicationResumed</c> on started scripts.</summary>
    public void OnApplicationResumed() => Signal(nameof(IOnApplicationResumed), nameof(OnApplicationResumed));

    /// <summary>Run <c>OnLowMemory</c> on started scripts.</summary>
    public void OnLowMemory() => Signal(nameof(IOnLowMemory), nameof(OnLowMemory));

    /// <summary>
    /// Destroy <paramref name="node"/> and its descendants: <c>OnDisable</c> and
    /// <c>OnDestroy</c> run on their scripts before the nodes go.
    /// </summary>
    public void Destroy(Node node)
    {
        ArgumentNullException.ThrowIfNull(node);
        Finish(NativeMethods.acacia_script_harness_destroy(Handle, node.Inner), nameof(Destroy));
    }

    /// <summary>
    /// Free the world and the scripts still attached to it, without running their
    /// <c>OnDisable</c> or <c>OnDestroy</c>.
    /// </summary>
    public void Dispose()
    {
        if (_handle == 0)
            return;
        StatusCode status = NativeMethods.acacia_script_harness_uninstall(_handle);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("The script harness world did not uninstall", status)
            );
        _handle = 0;
        ScriptRuntime.ScriptHarnessInstalled = false;
        ScriptBridge.CallbackFaultContained -= OnCallbackFault;
        AttachedScript[] remaining;
        ulong[] handles;
        AssetId[] cachedSettings;
        lock (_gate)
        {
            handles = _scripts.Keys.ToArray();
            remaining = _scripts.Values.ToArray();
            cachedSettings = _cachedSettings.ToArray();
            _scripts.Clear();
            _cachedSettings.Clear();
            _faults.Clear();
        }
        foreach (AssetId assetId in cachedSettings)
            DataBridge.EvictManaged(assetId);
        // A destroyed script's handle is freed by the engine and may since hold another
        // object, so only a handle that still holds its own script is released here. It is
        // released as the play session's owner releases it, so no later play exit frees it again.
        for (int index = 0; index < handles.Length; index++)
        {
            if (ReferenceEquals(MarshalHelper.GetBehaviour(handles[index]), remaining[index].Script))
                PlayModeRuntime.ReleaseOwnedGCHandle(handles[index]);
        }
    }

    internal ulong Handle
    {
        get
        {
            ThrowIfDisposed();
            return _handle;
        }
    }

    private void ThrowIfDisposed() => ObjectDisposedException.ThrowIf(_handle == 0, this);

    private void Signal(string callbackInterface, string operation)
    {
        if (!LifecycleCallbackContract.TryGetCallbackBit(callbackInterface, out ushort bit))
            throw new InvalidOperationException($"`{callbackInterface}` is not a lifecycle callback.");
        Finish(NativeMethods.acacia_script_harness_application_signal(Handle, bit), operation);
    }

    private void OnCallbackFault(string operation, ulong gcHandle, Exception error)
    {
        lock (_gate)
        {
            if (!_scripts.TryGetValue(gcHandle, out AttachedScript script))
                return;
            string callback = operation.StartsWith("Invoke", StringComparison.Ordinal)
                ? operation["Invoke".Length..]
                : operation;
            _faults.Add(
                new InvalidOperationException(
                    $"`{script.Script.GetType().FullName}` faulted in {callback} on node {script.Node.Inner.Bits:X}",
                    error
                )
            );
        }
    }

    /// <summary>Throw when the native call failed or a script callback threw during it.</summary>
    internal void Finish(StatusCode status, string operation)
    {
        Exception[] faults;
        lock (_gate)
        {
            faults = _faults.ToArray();
            _faults.Clear();
        }
        if (status != StatusCode.Ok)
        {
            string message = NativeErrors.Describe($"ScriptHarness.{operation} failed", status);
            throw faults.Length == 0
                ? new InvalidOperationException(message)
                : new InvalidOperationException(message, new AggregateException(faults));
        }
        if (faults.Length > 0)
        {
            string names = string.Join("; ", faults.Select(fault => fault.Message));
            throw new AggregateException($"A script callback faulted: {names}", faults);
        }
    }

    private readonly record struct AttachedScript(AcaciaScript Script, Node Node);
}
