using System.Buffers.Binary;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class PlayModeEnterOmissionTests : IDisposable
{
    public PlayModeEnterOmissionTests()
    {
        PlayModeRuntime.InvokeExit();
        ManagedServiceStartGate.ResetForTests();
    }

    public void Dispose()
    {
        PlayModeRuntime.InvokeExit();
        ManagedServiceStartGate.ResetForTests();
    }

    [Fact]
    public unsafe void MissingFactoryAndRegisteredBindFailureHaveTheSameOmissionWireShape()
    {
        string bindingFailureName = typeof(ManagedHandleBindingFailureScript).FullName!;
        RegisterScript<ManagedHandleBindingFailureScript>(0x4d48_4246, static () =>
            new ManagedHandleBindingFailureScript()
        );
        using var fieldMap = new LoadedFieldMapScope();
        nint missingResponse = 0;
        nint bindingResponse = 0;

        try
        {
            int missingCount = InvokeEnter(
                EncodeEntries([("Game.DeletedScript", 0x0000_0001_0000_7101UL)]),
                out missingResponse,
                out int missingLength
            );
            int bindingCount = InvokeEnter(
                EncodeEntries([(bindingFailureName, 0x0000_0001_0000_7102UL)]),
                out bindingResponse,
                out int bindingLength
            );

            Assert.Equal(0, missingCount);
            Assert.Equal(0, missingLength);
            Assert.Equal(0, bindingCount);
            Assert.Equal(0, bindingLength);
            Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        }
        finally
        {
            PlayModeRuntime.InvokeFree(missingResponse);
            PlayModeRuntime.InvokeFree(bindingResponse);
        }
    }

    /// <summary>
    /// The engine asks again at every attach pass and warns once, so a line
    /// from here would repeat for as long as the script waits.
    /// </summary>
    [Fact]
    public void AScriptWithoutAFactoryIsLeftToTheEngineToReport()
    {
        using var fieldMap = new LoadedFieldMapScope();
        nint response = 0;
        var originalError = Console.Error;
        var errorText = new StringWriter();

        Console.SetError(errorText);
        try
        {
            InvokeEnter(EncodeEntries([("Game.DeletedScript", 0x0000_0001_0000_7104UL)]), out response, out _);
        }
        finally
        {
            Console.SetError(originalError);
            PlayModeRuntime.InvokeFree(response);
        }

        Assert.Equal("", errorText.ToString());
    }

    [Fact]
    public unsafe void MixedBatchReturnsOnlyTheBoundRegisteredInstance()
    {
        string attachedName = typeof(ManagedHandleEnterScript).FullName!;
        string bindingFailureName = typeof(ManagedHandleBindingFailureScript).FullName!;
        ulong attachedTypeId = RegisterScript<ManagedHandleEnterScript>(0x4d48_454e, static () =>
            new ManagedHandleEnterScript()
        );
        RegisterScript<ManagedHandleBindingFailureScript>(0x4d48_4246, static () =>
            new ManagedHandleBindingFailureScript()
        );
        using var fieldMap = new LoadedFieldMapScope();
        const ulong attachedEntity = 0x0000_0001_0000_7201;
        nint response = 0;

        try
        {
            int count = InvokeEnter(
                EncodeEntries([
                    (attachedName, attachedEntity),
                    ("Game.DeletedScript", 0x0000_0001_0000_7202UL),
                    (bindingFailureName, 0x0000_0001_0000_7203UL),
                ]),
                out response,
                out int responseLength
            );

            Assert.Equal(1, count);
            Assert.Equal(32, responseLength);
            Assert.Equal(attachedEntity, checked((ulong)Marshal.ReadInt64(response)));
            Assert.Equal(attachedTypeId, unchecked((ulong)Marshal.ReadInt64(response, 8)));
            Assert.NotEqual(0, Marshal.ReadInt64(response, 16));
            Assert.Equal(1, PlayModeRuntime.ActiveGCHandleCount);
        }
        finally
        {
            PlayModeRuntime.InvokeFree(response);
        }

        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
    }

    [Fact]
    public unsafe void TruncatedRequestRejectsEarlierCreatedInstancesAndReturnsNoPartialResponse()
    {
        string attachedName = typeof(ManagedHandleEnterScript).FullName!;
        RegisterScript<ManagedHandleEnterScript>(0x4d48_454e, static () => new ManagedHandleEnterScript());
        using var fieldMap = new LoadedFieldMapScope();
        byte[] validPrefix = EncodeEntries([(attachedName, 0x0000_0001_0000_7301UL)]);
        byte[] request = new byte[validPrefix.Length + 8];
        validPrefix.CopyTo(request, 0);
        BinaryPrimitives.WriteUInt64LittleEndian(request.AsSpan(validPrefix.Length), 0x0000_0001_0000_7302UL);
        nint response = 0;

        try
        {
            int count = InvokeEnter(request, out response, out int responseLength);

            Assert.Equal(-1, count);
            Assert.Equal(0, response);
            Assert.Equal(0, responseLength);
            Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        }
        finally
        {
            PlayModeRuntime.InvokeFree(response);
        }
    }

    private static ulong RegisterScript<T>(ulong layoutId, Func<T> factory)
        where T : AcaciaScript
    {
        string name = typeof(T).FullName ?? typeof(T).Name;
        ulong typeId = System.IO.Hashing.XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(name));
        if (typeId == 0)
            typeId = 1;
        ScriptRuntime.RegisterManagedScriptFactory<T>(typeId, layoutId, name, 0, factory);
        return typeId;
    }

    private static byte[] EncodeEntries(IReadOnlyList<(string ScriptName, ulong EntityBits)> entries)
    {
        int requestLength = entries.Sum(entry => checked(14 + Encoding.UTF8.GetByteCount(entry.ScriptName)));
        var request = new byte[requestLength];
        int offset = 0;
        foreach ((string scriptName, ulong entityBits) in entries)
        {
            byte[] nameBytes = Encoding.UTF8.GetBytes(scriptName);
            BinaryPrimitives.WriteUInt64LittleEndian(request.AsSpan(offset), entityBits);
            offset += 8;
            BinaryPrimitives.WriteUInt16LittleEndian(request.AsSpan(offset), checked((ushort)nameBytes.Length));
            offset += 2;
            nameBytes.CopyTo(request.AsSpan(offset));
            offset += nameBytes.Length;
            BinaryPrimitives.WriteUInt32LittleEndian(request.AsSpan(offset), 0);
            offset += 4;
        }
        return request;
    }

    private static unsafe int InvokeEnter(byte[] request, out nint response, out int responseLength)
    {
        nint requestPtr = Marshal.AllocHGlobal(request.Length);
        try
        {
            Marshal.Copy(request, 0, requestPtr, request.Length);
            nint responsePtr = 0;
            int outputLength = 0;
            int count = PlayModeRuntime.InvokeEnter(
                requestPtr,
                request.Length,
                (nint)(&responsePtr),
                (nint)(&outputLength)
            );
            response = responsePtr;
            responseLength = outputLength;
            return count;
        }
        finally
        {
            Marshal.FreeHGlobal(requestPtr);
        }
    }

    private sealed class LoadedFieldMapScope : IDisposable
    {
        private readonly FieldInfo _field;
        private readonly bool _previous;

        internal LoadedFieldMapScope()
        {
            _field = typeof(ScriptRuntime).GetField("_fieldMapLoaded", BindingFlags.Static | BindingFlags.NonPublic)
                ?? throw new InvalidOperationException("ScriptRuntime field-map state is unavailable.");
            _previous = (bool)_field.GetValue(null)!;
            _field.SetValue(null, true);
        }

        public void Dispose()
        {
            _field.SetValue(null, _previous);
        }
    }
}
