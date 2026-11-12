using System.Buffers.Binary;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Acacia.Editor.Assets;

/// <summary>CoreCLR entry points the import worker uses to run declared asset importers.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class AssetImportWorkerBootstrap
{
    private static readonly object Gate = new();
    private static readonly List<AssetImporterEntry> Importers = new();
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    private static GCHandle resultHandle;
    private static byte[]? error;

    static AssetImportWorkerBootstrap()
    {
        // The worker's stdout carries its protocol frames, so whatever an
        // importer writes to the console goes to stderr instead.
        Console.SetOut(Console.Error);
    }

    /// <summary>
    /// Loads one assembly from <paramref name="imagePtr"/>, the bytes the worker
    /// verified, and returns the importers its declaration table lists.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(LoadAssembly))]
    public static unsafe int LoadAssembly(
        byte* pathPtr,
        int pathLen,
        byte* imagePtr,
        int imageLen,
        byte** resultPtr,
        int* resultLen)
    {
        lock (Gate)
        {
            if (!Begin(resultPtr, resultLen))
            {
                return -1;
            }

            try
            {
                var path = DecodeString(pathPtr, pathLen);
                if (imagePtr is null || imageLen <= 0)
                {
                    throw new ArgumentException("The import worker passed an empty assembly image.");
                }

                var image = new ReadOnlySpan<byte>(imagePtr, imageLen).ToArray();
                var assembly = new EditorPluginLoadContext(new[] { path }).LoadPlugin(path, image);
                var declared = EditorDeclarationTable.Read(assembly, null)?.Importers
                    ?? Array.Empty<AssetImporterEntry>();
                var importers = new List<WorkerImporterDeclaration>();
                foreach (var entry in declared)
                {
                    importers.Add(ToDto(Importers.Count, entry.Descriptor));
                    Importers.Add(entry);
                }

                return Publish(JsonSerializer.SerializeToUtf8Bytes(importers, JsonOptions), resultPtr, resultLen);
            }
            catch (Exception ex)
            {
                return Fail(ex);
            }
        }
    }

    /// <summary>
    /// Runs the importer <paramref name="handle"/> names on one source file and
    /// returns its outputs: a little-endian header length, the JSON header and
    /// the concatenated output data, main asset first.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(Import))]
    public static unsafe int Import(
        int handle,
        byte* sourcePathPtr,
        int sourcePathLen,
        byte** resultPtr,
        int* resultLen)
    {
        lock (Gate)
        {
            if (!Begin(resultPtr, resultLen))
            {
                return -1;
            }

            try
            {
                if (handle < 0 || handle >= Importers.Count)
                {
                    throw new ArgumentOutOfRangeException(nameof(handle), handle, "Unknown asset importer handle.");
                }

                var entry = Importers[handle];
                var context = new AssetImportContext(DecodeString(sourcePathPtr, sourcePathLen));
                entry.Create().Import(context);
                var main = context.Main ?? throw new InvalidOperationException(
                    $"Asset importer '{entry.Descriptor.Id}' did not set its main asset.");
                return Publish(EncodeOutputs(context.Outputs.Prepend(main).ToArray()), resultPtr, resultLen);
            }
            catch (Exception ex)
            {
                return Fail(ex);
            }
        }
    }

    [UnmanagedCallersOnly(EntryPoint = nameof(FreeResult))]
    public static void FreeResult()
    {
        lock (Gate)
        {
            FreeResultHandle();
        }
    }

    /// <summary>Copies the last failure's message; with a null buffer, returns its length.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadError))]
    public static unsafe int ReadError(byte* output, int capacity)
    {
        lock (Gate)
        {
            var bytes = error;
            if (bytes is null) return 0;
            if (output is null && capacity == 0) return bytes.Length;
            if (output is null || capacity < bytes.Length) return -1;
            bytes.CopyTo(new Span<byte>(output, capacity));
            error = null;
            return bytes.Length;
        }
    }

    private static unsafe bool Begin(byte** resultPtr, int* resultLen)
    {
        if (resultPtr is null || resultLen is null)
        {
            return false;
        }

        *resultPtr = null;
        *resultLen = 0;
        FreeResultHandle();
        error = null;
        return true;
    }

    private static unsafe int Publish(byte[] bytes, byte** resultPtr, int* resultLen)
    {
        resultHandle = GCHandle.Alloc(bytes, GCHandleType.Pinned);
        *resultPtr = (byte*)resultHandle.AddrOfPinnedObject();
        *resultLen = bytes.Length;
        return 0;
    }

    private static int Fail(Exception exception)
    {
        error = Encoding.UTF8.GetBytes(exception.ToString());
        return -2;
    }

    private static byte[] EncodeOutputs(IReadOnlyList<AssetImportOutput> outputs)
    {
        var header = JsonSerializer.SerializeToUtf8Bytes(
            new WorkerImportHeader(outputs
                .Select(output => new WorkerImportOutput(output.Name, output.IsText ? "text" : "bytes", output.Data.Length))
                .ToArray()),
            JsonOptions);
        var result = new byte[sizeof(uint) + header.Length + outputs.Sum(output => output.Data.Length)];
        BinaryPrimitives.WriteUInt32LittleEndian(result, (uint)header.Length);
        header.CopyTo(result, sizeof(uint));
        var offset = sizeof(uint) + header.Length;
        foreach (var output in outputs)
        {
            output.Data.CopyTo(result, offset);
            offset += output.Data.Length;
        }

        return result;
    }

    private static unsafe string DecodeString(byte* valuePtr, int valueLen)
    {
        if (valuePtr is null || valueLen <= 0)
        {
            throw new ArgumentException("The import worker passed an invalid UTF-8 buffer.");
        }

        return Encoding.UTF8.GetString(valuePtr, valueLen);
    }

    private static WorkerImporterDeclaration ToDto(int handle, AssetImporterDescriptor descriptor) =>
        new(
            handle,
            descriptor.Id,
            descriptor.AlgorithmVersion,
            descriptor.Package,
            descriptor.Extensions,
            descriptor.Stage == AssetImportStage.Source ? "source" : "aggregate");

    private static void FreeResultHandle()
    {
        if (resultHandle.IsAllocated)
        {
            resultHandle.Free();
        }
    }
}

internal sealed record WorkerImporterDeclaration(
    int Handle,
    string Id,
    string AlgorithmVersion,
    string Package,
    IReadOnlyList<string> Extensions,
    string Stage);

internal sealed record WorkerImportHeader(IReadOnlyList<WorkerImportOutput> Outputs);

internal sealed record WorkerImportOutput(string? Name, string Kind, int Length);
