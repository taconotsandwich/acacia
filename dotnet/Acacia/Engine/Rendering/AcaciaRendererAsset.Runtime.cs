#nullable enable

using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

public abstract partial class AcaciaRendererAsset
{
    private delegate int FeatureStringReader(uint kind, IntPtr rendererIdPtr, int index, IntPtr outBuffer, int len);

    private CameraSourceKind TargetCameraKind => IsRenderer2D ? CameraSourceKind.Camera2D : CameraSourceKind.Camera3D;

    public int FeatureCount =>
        WithRendererAddress((kind, ptr) => NativeMethods.acacia_renderer_get_feature_count(kind, ptr));

    public AcaciaRenderFeatureInfo? GetFeature(int index) =>
        WithRendererAddress(
            (kind, ptr) =>
            {
                if (index < 0 || index >= NativeMethods.acacia_renderer_get_feature_count(kind, ptr))
                    return (AcaciaRenderFeatureInfo?)null;

                var id = ReadFeatureString(kind, ptr, index, NativeMethods.acacia_renderer_get_feature_id);
                var name = ReadFeatureString(kind, ptr, index, NativeMethods.acacia_renderer_get_feature_name);
                if (id == null || name == null)
                    return null;

                var enabled = RuntimeReferenceGuards.ReadBoolByte(
                    NativeMethods.acacia_renderer_get_feature_enabled(kind, ptr, index),
                    nameof(AcaciaRenderFeatureInfo.Enabled)
                );
                return new AcaciaRenderFeatureInfo(index, id, name, enabled);
            }
        );

    public IReadOnlyList<AcaciaRenderFeatureInfo> GetFeatures()
    {
        int count = FeatureCount;
        var result = new List<AcaciaRenderFeatureInfo>(count);
        for (int i = 0; i < count; i++)
        {
            var info = GetFeature(i);
            if (info.HasValue)
                result.Add(info.Value);
        }
        return result;
    }

    public void SetFeatureEnabled(string featureId, bool enabled)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(featureId);

        var bytes = RuntimeReferenceGuards.GetUtf8Bytes(featureId, nameof(featureId));
        WithRendererAddress(
            (kind, rendererPtr) =>
            {
                unsafe
                {
                    fixed (byte* idPtr = bytes)
                    {
                        var status = NativeMethods.acacia_renderer_set_feature_enabled(
                            kind,
                            rendererPtr,
                            (IntPtr)idPtr,
                            bytes.Length,
                            enabled ? (byte)1 : (byte)0
                        );
                        if (status != StatusCode.Ok)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe($"Failed to set render feature '{featureId}'", status)
                            );
                        }
                    }
                }
                return 0;
            }
        );
    }

    public void SetFeatureSetting(string featureId, string key, object value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(featureId);
        ArgumentException.ThrowIfNullOrWhiteSpace(key);
        ArgumentNullException.ThrowIfNull(value);

        var idBytes = RuntimeReferenceGuards.GetUtf8Bytes(featureId, nameof(featureId));
        var keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        var valueBytes = BinaryValueWriter.EncodeValue(value);
        WithRendererAddress(
            (kind, rendererPtr) =>
            {
                unsafe
                {
                    fixed (byte* idPtr = idBytes)
                    fixed (byte* keyPtr = keyBytes)
                    fixed (byte* valuePtr = valueBytes)
                    {
                        var status = NativeMethods.acacia_renderer_set_feature_setting(
                            kind,
                            rendererPtr,
                            (IntPtr)idPtr,
                            idBytes.Length,
                            (IntPtr)keyPtr,
                            keyBytes.Length,
                            (IntPtr)valuePtr,
                            valueBytes.Length
                        );
                        if (status != StatusCode.Ok)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe(
                                    $"Failed to set setting '{key}' on render feature '{featureId}'",
                                    status
                                )
                            );
                        }
                    }
                }
                return 0;
            }
        );
    }

    public void InsertFeature(
        string featureId,
        bool enabled = true,
        RenderPassEvent? renderPassEvent = null,
        int? order = null,
        IReadOnlyDictionary<string, object>? settings = null
    )
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(featureId);
        if (renderPassEvent is { } passEvent)
            EnumGuards.ThrowIfUndefined(passEvent, nameof(renderPassEvent));

        var idBytes = RuntimeReferenceGuards.GetUtf8Bytes(featureId, nameof(featureId));
        var eventBytes = renderPassEvent is { } specifiedEvent
            ? RuntimeReferenceGuards.GetUtf8Bytes(specifiedEvent.ToString(), nameof(renderPassEvent))
            : Array.Empty<byte>();
        var settingsBytes = settings is { Count: > 0 } ? BinaryValueWriter.EncodeTable(settings) : Array.Empty<byte>();

        WithRendererAddress(
            (kind, rendererPtr) =>
            {
                unsafe
                {
                    fixed (byte* idPtr = idBytes)
                    fixed (byte* eventPtr = eventBytes)
                    fixed (byte* settingsPtr = settingsBytes)
                    {
                        var status = NativeMethods.acacia_renderer_insert_feature(
                            kind,
                            rendererPtr,
                            (IntPtr)idPtr,
                            idBytes.Length,
                            enabled ? (byte)1 : (byte)0,
                            eventBytes.Length == 0 ? IntPtr.Zero : (IntPtr)eventPtr,
                            eventBytes.Length,
                            order.HasValue ? (byte)1 : (byte)0,
                            order ?? 0,
                            settingsBytes.Length == 0 ? IntPtr.Zero : (IntPtr)settingsPtr,
                            settingsBytes.Length
                        );
                        if (status != StatusCode.Ok)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe($"Failed to insert render feature '{featureId}'", status)
                            );
                        }
                    }
                }
                return 0;
            }
        );
    }

    public void RemoveFeature(string featureId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(featureId);

        var idBytes = RuntimeReferenceGuards.GetUtf8Bytes(featureId, nameof(featureId));
        WithRendererAddress(
            (kind, rendererPtr) =>
            {
                unsafe
                {
                    fixed (byte* idPtr = idBytes)
                    {
                        var status = NativeMethods.acacia_renderer_remove_feature(
                            kind,
                            rendererPtr,
                            (IntPtr)idPtr,
                            idBytes.Length
                        );
                        if (status != StatusCode.Ok)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe($"Failed to remove render feature '{featureId}'", status)
                            );
                        }
                    }
                }
                return 0;
            }
        );
    }

    public void MoveFeature(string featureId, RenderPassEvent? renderPassEvent, int order)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(featureId);
        if (renderPassEvent is { } passEvent)
            EnumGuards.ThrowIfUndefined(passEvent, nameof(renderPassEvent));

        var idBytes = RuntimeReferenceGuards.GetUtf8Bytes(featureId, nameof(featureId));
        var eventBytes = renderPassEvent is { } specifiedEvent
            ? RuntimeReferenceGuards.GetUtf8Bytes(specifiedEvent.ToString(), nameof(renderPassEvent))
            : Array.Empty<byte>();
        WithRendererAddress(
            (kind, rendererPtr) =>
            {
                unsafe
                {
                    fixed (byte* idPtr = idBytes)
                    fixed (byte* eventPtr = eventBytes)
                    {
                        var status = NativeMethods.acacia_renderer_move_feature(
                            kind,
                            rendererPtr,
                            (IntPtr)idPtr,
                            idBytes.Length,
                            eventBytes.Length == 0 ? IntPtr.Zero : (IntPtr)eventPtr,
                            eventBytes.Length,
                            order
                        );
                        if (status != StatusCode.Ok)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe($"Failed to move render feature '{featureId}'", status)
                            );
                        }
                    }
                }
                return 0;
            }
        );
    }

    public SettingSchema GetSettingInfo(string? featureId = null)
    {
        var idBytes = !string.IsNullOrWhiteSpace(featureId)
            ? RuntimeReferenceGuards.GetUtf8Bytes(featureId, nameof(featureId))
            : Array.Empty<byte>();
        return WithRendererAddress(
            (kind, rendererPtr) =>
            {
                unsafe
                {
                    fixed (byte* idPtr = idBytes)
                    {
                        uint required = 0;
                        var probe = NativeMethods.acacia_renderer_get_setting_info(
                            kind,
                            rendererPtr,
                            idBytes.Length == 0 ? IntPtr.Zero : (IntPtr)idPtr,
                            idBytes.Length,
                            IntPtr.Zero,
                            0,
                            (IntPtr)(&required)
                        );
                        if (required == 0 && probe != StatusCode.Ok)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe("Failed to query setting schema", probe)
                            );
                        }

                        var buffer = new byte[required];
                        fixed (byte* outPtr = buffer)
                        {
                            var status = NativeMethods.acacia_renderer_get_setting_info(
                                kind,
                                rendererPtr,
                                idBytes.Length == 0 ? IntPtr.Zero : (IntPtr)idPtr,
                                idBytes.Length,
                                (IntPtr)outPtr,
                                required,
                                (IntPtr)(&required)
                            );
                            if (status != StatusCode.Ok)
                            {
                                throw new InvalidOperationException(
                                    NativeErrors.Describe("Failed to read setting schema", status)
                                );
                            }
                        }
                        return SettingSchema.Decode(buffer);
                    }
                }
            }
        );
    }

    internal void SubmitScriptFeaturePasses(AcaciaRenderFeatureAsset feature, AcaciaRenderCamera camera)
    {
        ArgumentNullException.ThrowIfNull(feature);
        ArgumentNullException.ThrowIfNull(camera);
        if (feature.Event is not { } renderPassEvent)
            throw new InvalidOperationException(
                $"Script render feature '{feature.FeatureId}' must specify an Event before submitting passes."
            );

        var passes = new AcaciaRenderPasses();
        feature.RecordPasses(passes, camera);
        byte[] payload = passes.ToBytes();
        byte[] idBytes = RuntimeReferenceGuards.GetUtf8Bytes(feature.FeatureId.Value, nameof(feature));
        byte[] eventBytes = RuntimeReferenceGuards.GetUtf8Bytes(renderPassEvent.ToString(), nameof(feature));
        ulong cameraEntity = camera.Entity is { } entity ? entity.Bits : 0UL;
        int order = feature.Order ?? 0;

        WithRendererAddress(
            (kind, rendererPtr) =>
            {
                unsafe
                {
                    fixed (byte* idPtr = idBytes)
                    fixed (byte* eventPtr = eventBytes)
                    fixed (byte* passesPtr = payload)
                    {
                        var status = NativeMethods.acacia_render_pipeline_submit_script_feature_passes(
                            kind,
                            rendererPtr,
                            (IntPtr)idPtr,
                            idBytes.Length,
                            (IntPtr)eventPtr,
                            eventBytes.Length,
                            order,
                            cameraEntity,
                            (IntPtr)passesPtr,
                            payload.Length
                        );
                        if (status != StatusCode.Ok)
                        {
                            throw new InvalidOperationException(
                                NativeErrors.Describe(
                                    $"Failed to submit script passes for feature '{feature.FeatureId}'",
                                    status
                                )
                            );
                        }
                    }
                }
                return 0;
            }
        );
    }

    internal static void ApplyRenderer(AcaciaRendererAsset renderer)
    {
        ArgumentNullException.ThrowIfNull(renderer);
        var errors = renderer
            .Validate()
            .Where(diagnostic => diagnostic.Severity == AcaciaRenderPipelineDiagnosticSeverity.Error)
            .ToArray();
        if (errors.Length > 0)
        {
            var message = string.Join(
                System.Environment.NewLine,
                errors.Select(error => $"{error.Code}: {error.Message}")
            );
            throw new InvalidOperationException($"Renderer asset is invalid:{System.Environment.NewLine}{message}");
        }

        ApplyConfigPayload(renderer.ToPipelineConfigPayload());
    }

    internal static void ApplyConfigPayload(byte[] configPayload)
    {
        ArgumentNullException.ThrowIfNull(configPayload);
        if (configPayload.Length == 0)
            throw new ArgumentException("Render pipeline config payload cannot be empty.", nameof(configPayload));

        unsafe
        {
            fixed (byte* ptr = configPayload)
            {
                var status = NativeMethods.acacia_render_pipeline_apply_config((IntPtr)ptr, configPayload.Length);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe("Failed to apply render pipeline config", status)
                    );
                }
            }
        }
    }

    private T WithRendererAddress<T>(Func<uint, IntPtr, T> call)
    {
        uint kind = (uint)TargetCameraKind;
        if (Id.IsEmpty)
            return call(kind, IntPtr.Zero);

        Span<byte> idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(Id.Value, idBytes);
        unsafe
        {
            fixed (byte* ptr = idBytes)
            {
                return call(kind, (IntPtr)ptr);
            }
        }
    }

    private static string? ReadFeatureString(uint kind, IntPtr rendererPtr, int index, FeatureStringReader reader)
    {
        int required = reader(kind, rendererPtr, index, IntPtr.Zero, 0);
        if (required == 0)
            return null;
        if (required < 0)
            required = -required;

        var bytes = new byte[required];
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                int written = reader(kind, rendererPtr, index, (IntPtr)ptr, bytes.Length);
                if (written <= 0)
                    return null;
                return RuntimeReferenceGuards.GetUtf8String(bytes.AsSpan(0, written));
            }
        }
    }
}
