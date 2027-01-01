using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Acacia.Editor.CompilerServices;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Assets;

/// <summary>CoreCLR entry points the import worker uses to run declared asset importers.</summary>
internal static class AssetImportWorkerBootstrap
{
    private sealed record LoadedImporter(AssetImporterEntry Entry, JsonElement? SettingsSchema);

    private sealed record WorkerAnalyzeRequest(string SourcePath, string AssetPath);

    private sealed record WorkerAnalysisResult(IReadOnlyList<string> SourceInputs, IReadOnlyList<string> Dependencies);

    private sealed record WorkerImportRequest(string SourcePath, string AssetPath, IReadOnlyList<string> SourceInputs);

    private sealed record ActiveCancel(CancellationTokenSource Source, string ImporterId);

    private static readonly object Gate = new();
    private static readonly object CancelGate = new();
    private static readonly List<LoadedImporter> Importers = new();
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    private static unsafe delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> _readDependencyCallback;
    private static unsafe delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> _reportProgressCallback;
    private static unsafe delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> _isCancelledCallback;
    private static ActiveCancel? _activeCancel;
    private static GCHandle _resultHandle;
    private static byte[]? _error;

    static AssetImportWorkerBootstrap()
    {
        // The worker's stdout carries its protocol frames, so whatever an
        // importer writes to the console goes to stderr instead.
        Console.SetOut(Console.Error);
    }

    /// <summary>
    /// Loads one assembly from <paramref name="imagePtr"/>, the bytes the worker
    /// verified, and returns its declared importers framed as a little-endian
    /// header length, JSON declarations and each importer's default settings
    /// encoded as AVAL bytes.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(LoadAssembly))]
    public static unsafe int LoadAssembly(
        byte* pathPtr,
        int pathLen,
        byte* imagePtr,
        int imageLen,
        byte** resultPtr,
        int* resultLen
    )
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
                var importers = new List<WorkerImporterDeclaration>(declared.Count);
                var defaultBlobs = new List<byte[]>(declared.Count);
                var staged = new List<LoadedImporter>(declared.Count);
                var nextHandle = Importers.Count;
                foreach (var entry in declared)
                {
                    JsonElement? schema = null;
                    byte[] defaultsAval = Array.Empty<byte>();
                    if (entry.SettingsSchemaJson is not null)
                    {
                        using var doc = JsonDocument.Parse(entry.SettingsSchemaJson);
                        schema = doc.RootElement.Clone();
                        var instance = entry.Create();
                        var table = entry.WriteSettings(instance);
                        var normalized = NormalizeDefaultsTable(entry.Descriptor.Id, table, schema.Value);
                        defaultsAval = BinaryValueWriter.EncodeTable(normalized);
                    }

                    importers.Add(ToDto(nextHandle++, entry.Descriptor, schema, defaultsAval.Length));
                    defaultBlobs.Add(defaultsAval);
                    staged.Add(new LoadedImporter(entry, schema));
                }

                Importers.AddRange(staged);
                return Publish(EncodeDeclarations(importers, defaultBlobs), resultPtr, resultLen);
            }
            catch (Exception ex)
            {
                return Fail(ex);
            }
        }
    }

    /// <summary>Registers the worker callback used by <see cref="AssetImportContext.ReadDependency"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(SetReadDependencyCallback))]
    public static unsafe void SetReadDependencyCallback(
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> callback
    )
    {
        lock (Gate)
        {
            _readDependencyCallback = callback;
        }
    }

    /// <summary>Registers the worker callback used by <see cref="AssetImportContext.ReportProgress"/>.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(SetReportProgressCallback))]
    public static unsafe void SetReportProgressCallback(
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> callback
    )
    {
        lock (Gate)
        {
            _reportProgressCallback = callback;
        }
    }

    /// <summary>Registers the worker callback that checks whether the active import request is cancelled.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(SetIsCancelledCallback))]
    public static unsafe void SetIsCancelledCallback(delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> callback)
    {
        lock (Gate)
        {
            _isCancelledCallback = callback;
        }
    }

    /// <summary>
    /// Cancels the active managed import without acquiring <see cref="Gate"/>.
    /// Importer-registered <see cref="CancellationToken"/> callbacks are dispatched
    /// on the thread pool so they never execute on the coordinator-input thread.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(Cancel))]
    public static void Cancel()
    {
        ActiveCancel? active;
        lock (CancelGate)
        {
            active = _activeCancel;
        }

        if (active is null)
        {
            return;
        }

        ThreadPool.UnsafeQueueUserWorkItem(
            static target =>
            {
                try
                {
                    target.Source.Cancel(throwOnFirstException: false);
                }
                catch (ObjectDisposedException)
                {
                    // Import finished and disposed its CancellationTokenSource concurrently.
                }
                catch (Exception ex)
                {
                    Console.Error.WriteLine(
                        $"Asset importer '{target.ImporterId}' threw from a cancellation callback: {ex}"
                    );
                }
            },
            active,
            preferLocal: false
        );
    }

    /// <summary>
    /// Runs <see cref="AssetImporter.Analyze"/> for <paramref name="handle"/> on one
    /// framed request and returns JSON with its declared source inputs and dependencies.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(Analyze))]
    public static unsafe int Analyze(int handle, byte* requestPtr, int requestLen, byte** resultPtr, int* resultLen)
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

                var loaded = Importers[handle];
                DecodeFramedRequest(requestPtr, requestLen, out WorkerAnalyzeRequest request, out var settingsAval);
                var importer = CreateConfiguredImporter(loaded, settingsAval);
                var context = new AssetImportAnalysisContext(request.SourcePath, request.AssetPath);
                importer.CallAnalyze(context);
                var payload = JsonSerializer.SerializeToUtf8Bytes(
                    new WorkerAnalysisResult(context.SourceInputs, context.Dependencies),
                    JsonOptions
                );
                return Publish(payload, resultPtr, resultLen);
            }
            catch (Exception ex)
            {
                return Fail(ex);
            }
        }
    }

    /// <summary>
    /// Runs the importer <paramref name="handle"/> names on one framed import
    /// request (little-endian JSON header length, JSON metadata and AVAL
    /// settings bytes) and returns its outputs: a little-endian header length,
    /// the JSON header and the concatenated output data, main asset first.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(Import))]
    public static unsafe int Import(int handle, byte* requestPtr, int requestLen, byte** resultPtr, int* resultLen)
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

                var loaded = Importers[handle];
                DecodeFramedRequest(requestPtr, requestLen, out WorkerImportRequest request, out var settingsAval);
                var importer = CreateConfiguredImporter(loaded, settingsAval);
                using var cts = new CancellationTokenSource();
                lock (CancelGate)
                {
                    _activeCancel = new ActiveCancel(cts, loaded.Entry.Descriptor.Id);
                }

                if (IsCancelledNative())
                {
                    cts.Cancel();
                }

                var context = new AssetImportContext(
                    request.SourcePath,
                    request.AssetPath,
                    request.SourceInputs,
                    cts.Token,
                    ReadDependencyNative,
                    ReportProgressNative
                );
                try
                {
                    importer.CallImport(context);
                }
                finally
                {
                    context.Finish();
                    lock (CancelGate)
                    {
                        _activeCancel = null;
                    }
                }

                var main = context.Main
                    ?? throw new InvalidOperationException(
                        $"Asset importer '{loaded.Entry.Descriptor.Id}' did not set its main asset."
                    );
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
            var bytes = _error;
            if (bytes is null)
                return 0;
            if (output is null && capacity == 0)
                return bytes.Length;
            if (output is null || capacity < bytes.Length)
                return -1;
            bytes.CopyTo(new Span<byte>(output, capacity));
            _error = null;
            return bytes.Length;
        }
    }

    private static unsafe void DecodeFramedRequest<THeader>(
        byte* requestPtr,
        int requestLen,
        out THeader header,
        out ReadOnlySpan<byte> payload
    )
    {
        if (requestPtr is null || requestLen < sizeof(uint))
        {
            throw new ArgumentException("The import worker passed a truncated request buffer.");
        }

        var span = new ReadOnlySpan<byte>(requestPtr, requestLen);
        var headerLen = BinaryPrimitives.ReadUInt32LittleEndian(span);
        if (headerLen > (uint)(span.Length - sizeof(uint)))
        {
            throw new ArgumentException("The import worker passed a request with an invalid header length.");
        }

        var headerBytes = span.Slice(sizeof(uint), (int)headerLen);
        header = JsonSerializer.Deserialize<THeader>(headerBytes, JsonOptions)
            ?? throw new ArgumentException("The import worker passed a null request header.");
        payload = span.Slice(sizeof(uint) + (int)headerLen);
    }

    private static AssetImporter CreateConfiguredImporter(LoadedImporter loaded, ReadOnlySpan<byte> settingsAval)
    {
        var importer = loaded.Entry.Create();
        if (loaded.SettingsSchema is not { } schema)
        {
            return importer;
        }

        if (settingsAval.IsEmpty)
        {
            throw new ArgumentException("The import worker passed an empty settings buffer.");
        }

        var table = BinaryValueReader.DecodeTable(settingsAval);
        var prepared = PrepareIncomingSettingsTable(table, schema);
        loaded.Entry.ApplySettings(importer, prepared);
        return importer;
    }

    private static Dictionary<string, object> NormalizeDefaultsTable(
        string importerId,
        Dictionary<string, object> table,
        JsonElement schema
    )
    {
        var normalized = new Dictionary<string, object>(table.Count, StringComparer.Ordinal);
        foreach (var field in schema.GetProperty("fields").EnumerateArray())
        {
            var key = field.GetProperty("key").GetString()!;
            if (!table.TryGetValue(key, out var value))
            {
                throw new InvalidOperationException(
                    $"Asset importer '{importerId}' setting '{key}' was not written by its tree codec."
                );
            }

            normalized.Add(key, NormalizeDefaultValue(importerId, key, value, field.GetProperty("type")));
        }

        return normalized;
    }

    private static object NormalizeDefaultValue(string importerId, string path, object value, JsonElement type)
    {
        var kind = type.GetProperty("type").GetString();
        if (TreeReader.IsNull(value))
        {
            return kind switch
            {
                "string" => string.Empty,
                "array" => new List<object>(),
                "map" => new Dictionary<string, object>(StringComparer.Ordinal),
                _ => throw new InvalidOperationException(
                    $"Asset importer '{importerId}' setting '{path}' defaults to null; initialize setting fields to "
                        + "non-null values."
                ),
            };
        }

        switch (kind)
        {
            case "array":
            {
                var elementType = type.GetProperty("element");
                var items = (List<object>)value;
                var normalized = new List<object>(items.Count);
                for (var i = 0; i < items.Count; i++)
                {
                    normalized.Add(NormalizeDefaultValue(importerId, $"{path}[{i}]", items[i], elementType));
                }

                return normalized;
            }
            case "object":
            {
                var fields = type.GetProperty("fields");
                var table = (Dictionary<string, object>)value;
                var normalized = new Dictionary<string, object>(table.Count, StringComparer.Ordinal);
                foreach (var prop in fields.EnumerateObject())
                {
                    if (!table.TryGetValue(prop.Name, out var nested))
                    {
                        throw new InvalidOperationException(
                            $"Asset importer '{importerId}' setting '{path}.{prop.Name}' was not written by its codec."
                        );
                    }

                    normalized.Add(
                        prop.Name,
                        NormalizeDefaultValue(importerId, $"{path}.{prop.Name}", nested, prop.Value)
                    );
                }

                return normalized;
            }
            case "map":
            {
                var valueType = type.GetProperty("value");
                var table = (Dictionary<string, object>)value;
                var normalized = new Dictionary<string, object>(table.Count, StringComparer.Ordinal);
                foreach (var (rawKey, item) in table)
                {
                    var key = TreeReader.StringKey(rawKey);
                    normalized.Add(key, NormalizeDefaultValue(importerId, $"{path}.{key}", item, valueType));
                }

                return normalized;
            }
            default:
                return value;
        }
    }

    private static Dictionary<string, object> PrepareIncomingSettingsTable(
        Dictionary<string, object> table,
        JsonElement schema
    )
    {
        var prepared = new Dictionary<string, object>(table.Count, StringComparer.Ordinal);
        foreach (var field in schema.GetProperty("fields").EnumerateArray())
        {
            var key = field.GetProperty("key").GetString()!;
            if (table.TryGetValue(key, out var value))
            {
                prepared.Add(key, PrepareIncomingSettingsValue(value, field.GetProperty("type")));
            }
        }

        return prepared;
    }

    private static object PrepareIncomingSettingsValue(object value, JsonElement type)
    {
        var kind = type.GetProperty("type").GetString();
        switch (kind)
        {
            case "array":
            {
                var elementType = type.GetProperty("element");
                var items = (List<object>)value;
                var prepared = new List<object>(items.Count);
                foreach (var item in items)
                {
                    prepared.Add(PrepareIncomingSettingsValue(item, elementType));
                }

                return prepared;
            }
            case "object":
            {
                var fields = type.GetProperty("fields");
                var table = (Dictionary<string, object>)value;
                var prepared = new Dictionary<string, object>(table.Count, StringComparer.Ordinal);
                foreach (var prop in fields.EnumerateObject())
                {
                    if (table.TryGetValue(prop.Name, out var nested))
                    {
                        prepared.Add(prop.Name, PrepareIncomingSettingsValue(nested, prop.Value));
                    }
                }

                return prepared;
            }
            case "map":
            {
                var valueType = type.GetProperty("value");
                var table = (Dictionary<string, object>)value;
                var prepared = new Dictionary<string, object>(table.Count, StringComparer.Ordinal);
                foreach (var (key, item) in table)
                {
                    prepared.Add(TreeWriter.KeyOf(key), PrepareIncomingSettingsValue(item, valueType));
                }

                return prepared;
            }
            default:
                return value;
        }
    }

    private static byte[] EncodeDeclarations(
        IReadOnlyList<WorkerImporterDeclaration> declarations,
        IReadOnlyList<byte[]> defaultBlobs
    )
    {
        var header = JsonSerializer.SerializeToUtf8Bytes(declarations, JsonOptions);
        var total = sizeof(uint) + header.Length + defaultBlobs.Sum(blob => blob.Length);
        var result = new byte[total];
        BinaryPrimitives.WriteUInt32LittleEndian(result, (uint)header.Length);
        header.CopyTo(result, sizeof(uint));
        var offset = sizeof(uint) + header.Length;
        foreach (var blob in defaultBlobs)
        {
            blob.CopyTo(result, offset);
            offset += blob.Length;
        }

        return result;
    }

    private static unsafe byte[] ReadDependencyNative(string assetPath)
    {
        var callback = _readDependencyCallback;
        if (callback is null)
        {
            throw new InvalidOperationException("The import worker did not register its dependency reader.");
        }

        var pathBytes = Encoding.UTF8.GetBytes(assetPath);
        int size;
        fixed (byte* pathPtr = pathBytes)
        {
            size = callback(pathPtr, pathBytes.Length, null, 0);
        }

        if (size == 0)
        {
            return Array.Empty<byte>();
        }

        if (size > 0)
        {
            var data = new byte[size];
            fixed (byte* dataPtr = data)
            {
                var copied = callback(null, 0, dataPtr, size);
                if (copied != size)
                {
                    throw new InvalidOperationException($"The import worker failed to copy dependency '{assetPath}'.");
                }
            }

            return data;
        }

        var errSize = callback(null, -1, null, 0);
        if (errSize > 0)
        {
            var errBytes = new byte[errSize];
            fixed (byte* errPtr = errBytes)
            {
                var copied = callback(null, -1, errPtr, errSize);
                if (copied == errSize)
                {
                    throw new InvalidOperationException(Encoding.UTF8.GetString(errBytes));
                }
            }
        }

        throw new InvalidOperationException($"Failed to read asset dependency '{assetPath}'.");
    }

    private static unsafe bool IsCancelledNative() =>
        _isCancelledCallback is not null && _isCancelledCallback(null, 0, null, 0) != 0;

    private static unsafe void ReportProgressNative(string stage, long completed, long? total)
    {
        var callback = _reportProgressCallback;
        if (callback is null)
        {
            throw new InvalidOperationException("The import worker did not register its progress reporter.");
        }

        var stageBytes = Encoding.UTF8.GetBytes(stage);
        var payload = new byte[17 + stageBytes.Length];
        BinaryPrimitives.WriteInt64LittleEndian(payload.AsSpan(0, 8), completed);
        payload[8] = total.HasValue ? (byte)1 : (byte)0;
        BinaryPrimitives.WriteInt64LittleEndian(payload.AsSpan(9, 8), total ?? 0L);
        stageBytes.CopyTo(payload, 17);

        Span<byte> errBuf = stackalloc byte[512];
        int status;
        fixed (byte* payloadPtr = payload)
        fixed (byte* errPtr = errBuf)
        {
            status = callback(payloadPtr, payload.Length, errPtr, errBuf.Length);
        }

        if (status == 0)
        {
            return;
        }

        if (status > 0)
        {
            var message = Encoding.UTF8.GetString(errBuf[..Math.Min(status, errBuf.Length)]);
            throw new ArgumentOutOfRangeException(null, message);
        }

        throw new InvalidOperationException("The import worker rejected the progress update.");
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
        _error = null;
        return true;
    }

    private static unsafe int Publish(byte[] bytes, byte** resultPtr, int* resultLen)
    {
        _resultHandle = GCHandle.Alloc(bytes, GCHandleType.Pinned);
        *resultPtr = (byte*)_resultHandle.AddrOfPinnedObject();
        *resultLen = bytes.Length;
        return 0;
    }

    private static int Fail(Exception exception)
    {
        _error = Encoding.UTF8.GetBytes(exception.ToString());
        return -2;
    }

    private static byte[] EncodeOutputs(IReadOnlyList<AssetImportOutput> outputs)
    {
        var header = JsonSerializer.SerializeToUtf8Bytes(
            new WorkerImportHeader(
                outputs
                    .Select(output => new WorkerImportOutput(
                        output.Name,
                        output.Kind,
                        output.TypeName,
                        output.Data.Length
                    ))
                    .ToArray()
            ),
            JsonOptions
        );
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

    private static WorkerImporterDeclaration ToDto(
        int handle,
        AssetImporterDescriptor descriptor,
        JsonElement? settingsSchema,
        int defaultSettingsLength
    ) =>
        new(
            handle,
            descriptor.Id,
            descriptor.Version,
            descriptor.Package,
            descriptor.Extensions,
            settingsSchema,
            defaultSettingsLength
        );

    private static void FreeResultHandle()
    {
        if (_resultHandle.IsAllocated)
        {
            _resultHandle.Free();
        }
    }
}
