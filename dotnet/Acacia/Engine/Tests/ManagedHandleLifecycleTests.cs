using System.Buffers.Binary;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

internal sealed partial class ManagedHandleCallbackFreeScript : AcaciaScript
{
    protected override ulong WovenScriptLayoutId => 0x4d48_4346;
}

internal sealed partial class ManagedHandleEnterScript : AcaciaScript
{
    protected override ulong WovenScriptLayoutId => 0x4d48_454e;
}

internal sealed partial class ManagedHandleBindingFailureScript : AcaciaScript3D
{
    protected override ulong WovenScriptLayoutId => 0x4d48_4246;
}

internal sealed partial class ManagedHandleThrowingFactoryScript : AcaciaScript
{
    protected override ulong WovenScriptLayoutId => 0x4d48_5446;
}

internal sealed partial class ManagedHandleLifecycleCallbackScript :
    AcaciaScript,
    IOnEnable,
    IOnDisable
{
    internal int EnableCount { get; private set; }
    internal int DisableCount { get; private set; }

    protected override ulong WovenScriptLayoutId => 0x4d48_4c43;

    public void OnEnable() => EnableCount++;

    public void OnDisable() => DisableCount++;
}

internal sealed partial class ManagedHandleEnableOnlyScript : AcaciaScript, IOnEnable
{
    internal int EnableCount { get; private set; }

    protected override ulong WovenScriptLayoutId => 0x4d48_454f;

    public void OnEnable() => EnableCount++;
}

internal sealed partial class ManagedHandleDisableOnlyScript : AcaciaScript, IOnDisable
{
    internal int DisableCount { get; private set; }

    protected override ulong WovenScriptLayoutId => 0x4d48_444f;

    public void OnDisable() => DisableCount++;
}

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ManagedHandleLifecycleTests : IDisposable
{
    public ManagedHandleLifecycleTests()
    {
        PlayModeRuntime.FreeGCHandleForTests = null;
        PlayModeRuntime.InvokeExit();
        ManagedServiceStartGate.ResetForTests();
    }

    public void Dispose()
    {
        PlayModeRuntime.FreeGCHandleForTests = null;
        PlayModeRuntime.InvokeExit();
        ManagedServiceStartGate.ResetForTests();
    }

    [Fact]
    public void CallbackFreeDestroyReleasesAndUnbindsManagedInstance()
    {
        var script = new ManagedHandleCallbackFreeScript();
        ulong typeId = RegisterScript<ManagedHandleCallbackFreeScript>(
            script.ScriptLayoutId,
            static () => new ManagedHandleCallbackFreeScript());
        ulong handle = MarshalHelper.Alloc(script);
        const ulong entityBits = 0x0000_0001_0000_6001;

        ScriptBridge.InvokeBindAttachment(handle, entityBits, typeId, 0x601, 1);
        Assert.Equal(1, PlayModeRuntime.ActiveGCHandleCount);

        ScriptBridge.InvokeDestroy(handle, entityBits);

        Assert.Null(MarshalHelper.GetBehaviour(handle));
        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        Assert.True(script.Destroyed.IsCancellationRequested);
        Assert.True(script.Disabled.IsCancellationRequested);
        Assert.False(script.Enabled);
        Assert.Equal(0UL, script.Entity.Inner.Bits);
        Assert.Throws<InvalidOperationException>(() => script.PacketOwnerKey);
    }

    [Fact]
    public void DuplicateDestroyDoesNotReleaseTheSameHandleTwice()
    {
        var script = new ManagedHandleCallbackFreeScript();
        ulong typeId = RegisterScript<ManagedHandleCallbackFreeScript>(
            script.ScriptLayoutId,
            static () => new ManagedHandleCallbackFreeScript());
        ulong handle = MarshalHelper.Alloc(script);
        const ulong entityBits = 0x0000_0001_0000_6004;
        int releaseCount = 0;
        PlayModeRuntime.FreeGCHandleForTests = releasedHandle =>
        {
            releaseCount++;
            MarshalHelper.Free(releasedHandle);
        };

        ScriptBridge.InvokeBindAttachment(handle, entityBits, typeId, 0x604, 1);
        ScriptBridge.InvokeDestroy(handle, entityBits);
        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptBridge.InvokeDestroy(handle, entityBits));

        Assert.Equal(1, releaseCount);
        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
    }

    [Fact]
    public void ExitFallsBackToAdministrativeDrainAfterOwnedHandleReleaseFails()
    {
        var failingScript = new ManagedHandleCallbackFreeScript();
        var liveScript = new ManagedHandleCallbackFreeScript();
        ulong failingHandle = MarshalHelper.Alloc(failingScript);
        ulong liveHandle = MarshalHelper.Alloc(liveScript);
        PlayModeRuntime.TrackGCHandle(failingHandle);
        PlayModeRuntime.TrackGCHandle(liveHandle);
        PlayModeRuntime.FreeGCHandleForTests = handle =>
        {
            if (handle == failingHandle)
                throw new InvalidOperationException("injected handle release failure");
            MarshalHelper.Free(handle);
        };

        try
        {
            PlayModeRuntime.InvokeExit();

            Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
            Assert.Null(MarshalHelper.GetBehaviour(failingHandle));
            Assert.Null(MarshalHelper.GetBehaviour(liveHandle));
            Assert.True(failingScript.Destroyed.IsCancellationRequested);
            Assert.True(failingScript.Disabled.IsCancellationRequested);
            Assert.False(failingScript.Enabled);
            Assert.Equal(0UL, failingScript.Entity.Inner.Bits);
            Assert.True(liveScript.Destroyed.IsCancellationRequested);
            Assert.True(liveScript.Disabled.IsCancellationRequested);
            Assert.False(liveScript.Enabled);
            Assert.Equal(0UL, liveScript.Entity.Inner.Bits);
        }
        finally
        {
            PlayModeRuntime.FreeGCHandleForTests = null;
            MarshalHelper.Free(failingHandle);
        }
    }

    [Fact]
    public void AcceptedAttachmentIsOwnedBeforeManagedBindingFails()
    {
        var script = new ManagedHandleBindingFailureScript();
        ulong typeId = RegisterScript<ManagedHandleBindingFailureScript>(
            script.ScriptLayoutId,
            static () => new ManagedHandleBindingFailureScript());
        ulong handle = MarshalHelper.Alloc(script);

        Assert.Throws<ScriptDispatchFatalException>(() =>
            ScriptBridge.InvokeBindAttachment(
                handle,
                0x0000_0001_0000_6002,
                typeId,
                0x602,
                1));
        Assert.Equal(1, PlayModeRuntime.ActiveGCHandleCount);

        PlayModeRuntime.InvokeExit();

        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
        Assert.True(script.Destroyed.IsCancellationRequested);
        Assert.True(script.Disabled.IsCancellationRequested);
        Assert.False(script.Enabled);
        Assert.Equal(0UL, script.Entity.Inner.Bits);
    }

    [Fact]
    public void DuplicateLifecycleControlsInvokeEachTransitionOnce()
    {
        var script = new ManagedHandleLifecycleCallbackScript();
        ulong typeId = RegisterScript<ManagedHandleLifecycleCallbackScript>(
            script.ScriptLayoutId,
            static () => new ManagedHandleLifecycleCallbackScript());
        ulong handle = MarshalHelper.Alloc(script);
        const ulong entityBits = 0x0000_0001_0000_6003;

        ScriptBridge.InvokeBindAttachment(handle, entityBits, typeId, 0x603, 1);
        Assert.True(script.Enabled);

        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);

        Assert.Equal(1, script.EnableCount);
        Assert.Equal(1, script.DisableCount);
        Assert.False(script.Enabled);

        ScriptBridge.InvokeDestroy(handle, entityBits);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
    }

    [Fact]
    public void EnableOnlyLifecycleResynchronizesAcrossDisableControls()
    {
        var script = new ManagedHandleEnableOnlyScript();
        ulong typeId = RegisterScript<ManagedHandleEnableOnlyScript>(
            script.ScriptLayoutId,
            static () => new ManagedHandleEnableOnlyScript());
        ulong handle = MarshalHelper.Alloc(script);
        const ulong entityBits = 0x0000_0001_0000_6005;

        ScriptBridge.InvokeBindAttachment(handle, entityBits, typeId, 0x605, 1);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeEnable(handle, entityBits);

        Assert.Equal(2, script.EnableCount);
        Assert.True(script.Enabled);

        ScriptBridge.InvokeDestroy(handle, entityBits);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
    }

    [Fact]
    public void DisableOnlyLifecycleResynchronizesAcrossEnableControls()
    {
        var script = new ManagedHandleDisableOnlyScript();
        ulong typeId = RegisterScript<ManagedHandleDisableOnlyScript>(
            script.ScriptLayoutId,
            static () => new ManagedHandleDisableOnlyScript());
        ulong handle = MarshalHelper.Alloc(script);
        const ulong entityBits = 0x0000_0001_0000_6006;

        ScriptBridge.InvokeBindAttachment(handle, entityBits, typeId, 0x606, 1);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);

        Assert.Equal(2, script.DisableCount);
        Assert.False(script.Enabled);

        ScriptBridge.InvokeDestroy(handle, entityBits);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
    }

    [Fact]
    public void InactiveAuthoredEnableWaitsForEnableControlToResetDisableToken()
    {
        var script = new ManagedHandleDisableOnlyScript();
        ulong typeId = RegisterScript<ManagedHandleDisableOnlyScript>(
            script.ScriptLayoutId,
            static () => new ManagedHandleDisableOnlyScript());
        ulong handle = MarshalHelper.Alloc(script);
        const ulong entityBits = 0x0000_0001_0000_6007;
        const ulong attachmentIdentity = 0x607;

        ScriptBridge.InvokeBindAttachment(
            handle,
            entityBits,
            typeId,
            attachmentIdentity,
            1);
        ScriptBridge.InvokeEnable(handle, entityBits);
        ScriptBridge.InvokeDisable(handle, entityBits);
        Assert.True(script.Disabled.IsCancellationRequested);

        ScriptBridge.InvokeBindAttachment(
            handle,
            entityBits,
            typeId,
            attachmentIdentity,
            1);
        Assert.True(script.Enabled);
        Assert.True(script.Disabled.IsCancellationRequested);

        ScriptBridge.InvokeEnable(handle, entityBits);
        Assert.False(script.Disabled.IsCancellationRequested);

        ScriptBridge.InvokeDestroy(handle, entityBits);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
    }

    [Fact]
    public unsafe void FreeReleasesUnclaimedEnterResponseHandle()
    {
        string scriptName = typeof(ManagedHandleEnterScript).FullName!;
        RegisterScript<ManagedHandleEnterScript>(
            0x4d48_454e,
            static () => new ManagedHandleEnterScript());
        FieldInfo fieldMapLoaded = typeof(ScriptRuntime).GetField(
            "_fieldMapLoaded",
            BindingFlags.Static | BindingFlags.NonPublic) ??
            throw new InvalidOperationException("ScriptRuntime field-map state is unavailable.");
        bool previousFieldMapLoaded = (bool)fieldMapLoaded.GetValue(null)!;
        fieldMapLoaded.SetValue(null, true);

        nint response = 0;
        try
        {
            ulong handle = EnterOne(
                scriptName,
                0x0000_0001_0000_6103,
                out response);
            AcaciaScript script = MarshalHelper.GetBehaviour(handle) ??
                throw new InvalidOperationException("Managed Enter handle was not live.");

            PlayModeRuntime.InvokeFree(response);
            response = 0;

            Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
            Assert.Null(MarshalHelper.GetBehaviour(handle));
            Assert.True(script.Destroyed.IsCancellationRequested);
            Assert.True(script.Disabled.IsCancellationRequested);
            Assert.False(script.Enabled);
            Assert.Equal(0UL, script.Entity.Inner.Bits);
        }
        finally
        {
            PlayModeRuntime.InvokeFree(response);
            fieldMapLoaded.SetValue(null, previousFieldMapLoaded);
        }
    }

    [Fact]
    public unsafe void FreePreservesClaimedEnterResponseHandle()
    {
        string scriptName = typeof(ManagedHandleEnterScript).FullName!;
        RegisterScript<ManagedHandleEnterScript>(
            0x4d48_454e,
            static () => new ManagedHandleEnterScript());
        FieldInfo fieldMapLoaded = typeof(ScriptRuntime).GetField(
            "_fieldMapLoaded",
            BindingFlags.Static | BindingFlags.NonPublic) ??
            throw new InvalidOperationException("ScriptRuntime field-map state is unavailable.");
        bool previousFieldMapLoaded = (bool)fieldMapLoaded.GetValue(null)!;
        fieldMapLoaded.SetValue(null, true);

        nint response = 0;
        try
        {
            ulong handle = EnterOne(
                scriptName,
                0x0000_0001_0000_6104,
                out response);
            Marshal.WriteInt64(response, 16, 0);

            PlayModeRuntime.InvokeFree(response);
            response = 0;

            Assert.Equal(1, PlayModeRuntime.ActiveGCHandleCount);
            Assert.NotNull(MarshalHelper.GetBehaviour(handle));

            PlayModeRuntime.InvokeExit();

            Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
            Assert.Null(MarshalHelper.GetBehaviour(handle));
        }
        finally
        {
            PlayModeRuntime.InvokeFree(response);
            fieldMapLoaded.SetValue(null, previousFieldMapLoaded);
        }
    }

    [Fact]
    public unsafe void EnterFailureReleasesHandlesCreatedEarlierInBatch()
    {
        string firstName = typeof(ManagedHandleEnterScript).FullName!;
        string throwingName = typeof(ManagedHandleThrowingFactoryScript).FullName!;
        ManagedHandleEnterScript? created = null;
        RegisterScript<ManagedHandleEnterScript>(
            0x4d48_454e,
            () => created = new ManagedHandleEnterScript());
        RegisterScript<ManagedHandleThrowingFactoryScript>(
            0x4d48_5446,
            static () => throw new InvalidOperationException("injected factory failure"));
        FieldInfo fieldMapLoaded = typeof(ScriptRuntime).GetField(
            "_fieldMapLoaded",
            BindingFlags.Static | BindingFlags.NonPublic) ??
            throw new InvalidOperationException("ScriptRuntime field-map state is unavailable.");
        bool previousFieldMapLoaded = (bool)fieldMapLoaded.GetValue(null)!;
        fieldMapLoaded.SetValue(null, true);

        try
        {
            int count = EnterMany(
                [
                    (firstName, 0x0000_0001_0000_6201),
                    (throwingName, 0x0000_0001_0000_6202),
                ],
                out nint response,
                out int responseLength);

            Assert.Equal(-1, count);
            Assert.Equal(0, response);
            Assert.Equal(0, responseLength);
            Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
            Assert.NotNull(created);
            Assert.True(created.Destroyed.IsCancellationRequested);
            Assert.True(created.Disabled.IsCancellationRequested);
            Assert.False(created.Enabled);
            Assert.Equal(0UL, created.Entity.Inner.Bits);
        }
        finally
        {
            fieldMapLoaded.SetValue(null, previousFieldMapLoaded);
        }
    }

    [Fact]
    public unsafe void MultipleEnterBatchesRemainOwnedUntilExit()
    {
        string scriptName = typeof(ManagedHandleEnterScript).FullName!;
        RegisterScript<ManagedHandleEnterScript>(
            0x4d48_454e,
            static () => new ManagedHandleEnterScript());
        FieldInfo fieldMapLoaded = typeof(ScriptRuntime).GetField(
            "_fieldMapLoaded",
            BindingFlags.Static | BindingFlags.NonPublic) ??
            throw new InvalidOperationException("ScriptRuntime field-map state is unavailable.");
        bool previousFieldMapLoaded = (bool)fieldMapLoaded.GetValue(null)!;
        fieldMapLoaded.SetValue(null, true);

        nint firstResponse = 0;
        nint secondResponse = 0;
        try
        {
            ulong firstHandle = EnterOne(
                scriptName,
                0x0000_0001_0000_6101,
                out firstResponse);
            ulong secondHandle = EnterOne(
                scriptName,
                0x0000_0001_0000_6102,
                out secondResponse);

            Assert.NotEqual(firstHandle, secondHandle);
            Assert.Equal(2, PlayModeRuntime.ActiveGCHandleCount);
            Assert.NotNull(MarshalHelper.GetBehaviour(firstHandle));
            Assert.NotNull(MarshalHelper.GetBehaviour(secondHandle));

            PlayModeRuntime.InvokeExit();

            Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
            Assert.Null(MarshalHelper.GetBehaviour(firstHandle));
            Assert.Null(MarshalHelper.GetBehaviour(secondHandle));
        }
        finally
        {
            PlayModeRuntime.InvokeFree(firstResponse);
            PlayModeRuntime.InvokeFree(secondResponse);
            fieldMapLoaded.SetValue(null, previousFieldMapLoaded);
        }
    }

    private static ulong RegisterScript<T>(ulong layoutId, Func<T> factory)
        where T : AcaciaScript, new()
    {
        string name = typeof(T).FullName ?? typeof(T).Name;
        ulong typeId = System.IO.Hashing.XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(name));
        if (typeId == 0)
            typeId = 1;
        ScriptRuntime.RegisterManagedScriptFactory<T>(typeId, layoutId, name, 0, factory);
        return typeId;
    }

    private static unsafe ulong EnterOne(string scriptName, ulong entityBits, out nint response)
    {
        byte[] nameBytes = Encoding.UTF8.GetBytes(scriptName);
        var request = new byte[checked(14 + nameBytes.Length)];
        BinaryPrimitives.WriteUInt64LittleEndian(request, entityBits);
        BinaryPrimitives.WriteUInt16LittleEndian(request.AsSpan(8), checked((ushort)nameBytes.Length));
        nameBytes.CopyTo(request.AsSpan(10));
        BinaryPrimitives.WriteUInt32LittleEndian(request.AsSpan(10 + nameBytes.Length), 0);

        nint requestPtr = Marshal.AllocHGlobal(request.Length);
        response = 0;
        try
        {
            Marshal.Copy(request, 0, requestPtr, request.Length);
            int responseLength = 0;
            nint responsePtr = 0;
            int count = PlayModeRuntime.InvokeEnter(
                requestPtr,
                request.Length,
                (nint)(&responsePtr),
                (nint)(&responseLength));
            Assert.Equal(1, count);
            Assert.Equal(32, responseLength);
            response = responsePtr;
            return checked((ulong)Marshal.ReadInt64(responsePtr, 16));
        }
        finally
        {
            Marshal.FreeHGlobal(requestPtr);
        }
    }

    private static unsafe int EnterMany(
        IReadOnlyList<(string ScriptName, ulong EntityBits)> entries,
        out nint response,
        out int responseLength)
    {
        int requestLength = 0;
        foreach ((string scriptName, _) in entries)
        {
            int nameLength = Encoding.UTF8.GetByteCount(scriptName);
            requestLength = checked(requestLength + 14 + nameLength);
        }

        var request = new byte[requestLength];
        int offset = 0;
        foreach ((string scriptName, ulong entityBits) in entries)
        {
            byte[] nameBytes = Encoding.UTF8.GetBytes(scriptName);
            BinaryPrimitives.WriteUInt64LittleEndian(request.AsSpan(offset), entityBits);
            offset += 8;
            BinaryPrimitives.WriteUInt16LittleEndian(
                request.AsSpan(offset),
                checked((ushort)nameBytes.Length));
            offset += 2;
            nameBytes.CopyTo(request.AsSpan(offset));
            offset += nameBytes.Length;
            BinaryPrimitives.WriteUInt32LittleEndian(request.AsSpan(offset), 0);
            offset += 4;
        }

        nint requestPtr = Marshal.AllocHGlobal(request.Length);
        try
        {
            Marshal.Copy(request, 0, requestPtr, request.Length);
            response = 0;
            responseLength = 0;
            nint responsePtr = 0;
            int outputLength = 0;
            int count = PlayModeRuntime.InvokeEnter(
                requestPtr,
                request.Length,
                (nint)(&responsePtr),
                (nint)(&outputLength));
            response = responsePtr;
            responseLength = outputLength;
            return count;
        }
        finally
        {
            Marshal.FreeHGlobal(requestPtr);
        }
    }
}
