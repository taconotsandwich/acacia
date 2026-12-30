#nullable enable
using System.Text.Json;

namespace Acacia.Engine.Rendering;

internal static class GraphicsRuntimeInfoJson
{
    internal static unsafe GraphicsRuntimeInfo Load()
    {
        int probe = NativeMethods.acacia_graphics_snapshot(IntPtr.Zero, 0);
        if (probe == int.MinValue)
            throw new InvalidOperationException(NativeErrors.Describe("Graphics runtime info is unavailable"));

        int length = probe < 0 ? checked(-probe) : probe;
        if (length == 0)
            throw new InvalidOperationException("Graphics runtime info was empty.");

        byte[] bytes = GC.AllocateUninitializedArray<byte>(length);
        int written;
        fixed (byte* ptr = bytes)
        {
            written = NativeMethods.acacia_graphics_snapshot((IntPtr)ptr, bytes.Length);
        }
        if (written == int.MinValue)
            throw new InvalidOperationException(NativeErrors.Describe("Graphics runtime info is unavailable"));
        if (written != length)
            throw new InvalidOperationException(
                $"Graphics runtime info changed size while being read ({length} to {written})."
            );

        return Parse(bytes);
    }

    internal static GraphicsRuntimeInfo Parse(ReadOnlyMemory<byte> utf8Json)
    {
        using JsonDocument document = JsonDocument.Parse(utf8Json);
        JsonElement root = document.RootElement;
        GraphicsBackendInfo active = ReadBackend(root.GetProperty("active_backend"));
        GraphicsAdapterInfo adapter = ReadAdapter(root.GetProperty("adapter"));
        GraphicsSelectionAttempt[] attempts = ReadArray(root.GetProperty("selection_attempts"), ReadSelectionAttempt);
        return new GraphicsRuntimeInfo(active, adapter, attempts);
    }

    private static GraphicsBackendInfo ReadBackend(JsonElement element) =>
        new(element.GetProperty("id").GetUInt64(), ReadRequiredString(element, "name"));

    private static GraphicsAdapterInfo ReadAdapter(JsonElement element) =>
        new(
            element.GetProperty("backend_id").GetUInt64(),
            element.GetProperty("backend_adapter_index").GetUInt32(),
            ReadRequiredString(element, "name"),
            ReadOptionalUInt32(element, "vendor_id"),
            ReadOptionalUInt32(element, "device_id"),
            ReadOptionalString(element, "driver"),
            ReadDeviceClass(element.GetProperty("device_class")),
            ReadFact(element.GetProperty("address_space"), ReadAddressSpace),
            ReadFact(element.GetProperty("power_class"), ReadPowerClass),
            ReadFact(element.GetProperty("removable"), static value => value.GetBoolean()),
            ReadFact(element.GetProperty("headless"), static value => value.GetBoolean()),
            ReadArray(element.GetProperty("queues"), ReadQueue),
            ReadArray(element.GetProperty("memory_heaps"), ReadMemoryHeap),
            ReadCapabilities(element.GetProperty("capabilities"))
        );

    private static GraphicsQueueInfo ReadQueue(JsonElement element) =>
        new(
            element.GetProperty("family_index").GetUInt32(),
            element.GetProperty("queue_count").GetUInt32(),
            (GraphicsQueueCapabilities)element.GetProperty("capability_bits").GetByte()
        );

    private static GraphicsMemoryHeapInfo ReadMemoryHeap(JsonElement element) =>
        new(
            element.GetProperty("index").GetUInt32(),
            (GraphicsMemoryProperties)element.GetProperty("property_bits").GetUInt16(),
            ReadFact(element.GetProperty("budget_bytes"), static value => value.GetUInt64()),
            ReadFact(element.GetProperty("used_bytes"), static value => value.GetUInt64())
        );

    private static GraphicsCapabilitiesInfo ReadCapabilities(JsonElement element) =>
        new(
            (GraphicsFeatures)element.GetProperty("feature_bits").GetUInt64(),
            ReadLimits(element.GetProperty("limits")),
            ReadArray(element.GetProperty("formats"), ReadTextureFormat),
            ReadFact(element.GetProperty("timestamp_period_picoseconds"), static value => value.GetUInt64())
        );

    private static GraphicsTextureFormatCapabilities ReadTextureFormat(JsonElement element) =>
        new(
            (GraphicsTextureFormat)element.GetProperty("format_code").GetUInt16(),
            (GraphicsTextureUsages)element.GetProperty("usage_bits").GetUInt32(),
            (GraphicsTextureFormatFeatures)element.GetProperty("feature_bits").GetUInt16()
        );

    private static GraphicsLimitsInfo ReadLimits(JsonElement element)
    {
        uint[] workgroupSize = ReadUInt32Array(element.GetProperty("max_compute_workgroup_size"));
        return new GraphicsLimitsInfo
        {
            Device = new GraphicsDeviceLimits
            {
                MaxTextureDimension1D = UInt32(element, "max_texture_dimension_1d"),
                MaxTextureDimension2D = UInt32(element, "max_texture_dimension_2d"),
                MaxTextureDimension3D = UInt32(element, "max_texture_dimension_3d"),
                MaxTextureArrayLayers = UInt32(element, "max_texture_array_layers"),
                MaxBindGroups = UInt32(element, "max_bind_groups"),
                MaxBindingsPerBindGroup = UInt32(element, "max_bindings_per_bind_group"),
                MaxSampledTexturesPerShaderStage = UInt32(element, "max_sampled_textures_per_shader_stage"),
                MaxSamplersPerShaderStage = UInt32(element, "max_samplers_per_shader_stage"),
                MaxStorageBuffersPerShaderStage = UInt32(element, "max_storage_buffers_per_shader_stage"),
                MaxStorageTexturesPerShaderStage = UInt32(element, "max_storage_textures_per_shader_stage"),
                MaxUniformBuffersPerShaderStage = UInt32(element, "max_uniform_buffers_per_shader_stage"),
                MaxUniformBufferBindingSize = UInt64(element, "max_uniform_buffer_binding_size"),
                MaxStorageBufferBindingSize = UInt64(element, "max_storage_buffer_binding_size"),
                MinUniformBufferOffsetAlignment = UInt32(element, "min_uniform_buffer_offset_alignment"),
                MinStorageBufferOffsetAlignment = UInt32(element, "min_storage_buffer_offset_alignment"),
                MaxBufferSize = UInt64(element, "max_buffer_size"),
                MaxVertexBuffers = UInt32(element, "max_vertex_buffers"),
                MaxVertexAttributes = UInt32(element, "max_vertex_attributes"),
                MaxVertexBufferArrayStride = UInt32(element, "max_vertex_buffer_array_stride"),
                MaxColorAttachments = UInt32(element, "max_color_attachments"),
                MaxComputeWorkgroupStorageSize = UInt32(element, "max_compute_workgroup_storage_size"),
                MaxComputeWorkgroupSizeX = workgroupSize.Length > 0 ? workgroupSize[0] : 0u,
                MaxComputeWorkgroupSizeY = workgroupSize.Length > 1 ? workgroupSize[1] : 0u,
                MaxComputeWorkgroupSizeZ = workgroupSize.Length > 2 ? workgroupSize[2] : 0u,
                MaxComputeInvocationsPerWorkgroup = UInt32(element, "max_compute_invocations_per_workgroup"),
                MaxComputeWorkgroupsPerDimension = UInt32(element, "max_compute_workgroups_per_dimension"),
            },
            MaxBindingArraySampledImageElementsPerShaderStage = UInt32(
                element,
                "max_binding_array_sampled_image_elements_per_shader_stage"
            ),
            MaxBindingArrayStorageImageElementsPerShaderStage = UInt32(
                element,
                "max_binding_array_storage_image_elements_per_shader_stage"
            ),
            MaxBindingArrayUniformBufferElementsPerShaderStage = UInt32(
                element,
                "max_binding_array_uniform_buffer_elements_per_shader_stage"
            ),
            MaxBindingArrayStorageBufferElementsPerShaderStage = UInt32(
                element,
                "max_binding_array_storage_buffer_elements_per_shader_stage"
            ),
            MaxBindingArraySamplerElementsPerShaderStage = UInt32(
                element,
                "max_binding_array_sampler_elements_per_shader_stage"
            ),
            MaxDynamicUniformBuffersPerPipelineLayout = UInt32(
                element,
                "max_dynamic_uniform_buffers_per_pipeline_layout"
            ),
            MaxDynamicStorageBuffersPerPipelineLayout = UInt32(
                element,
                "max_dynamic_storage_buffers_per_pipeline_layout"
            ),
            MaxInterStageShaderComponents = UInt32(element, "max_inter_stage_shader_components"),
            MaxInterStageShaderVariables = UInt32(element, "max_inter_stage_shader_variables"),
            MaxColorAttachmentBytesPerSample = UInt32(element, "max_color_attachment_bytes_per_sample"),
            MaxImmediateDataSize = UInt32(element, "max_immediate_data_size"),
            MaxNonSamplerBindings = UInt32(element, "max_non_sampler_bindings"),
            MaxMultiviewViewCount = UInt32(element, "max_multiview_view_count"),
        };
    }

    private static GraphicsSelectionAttempt ReadSelectionAttempt(JsonElement element)
    {
        JsonElement outcome = element.GetProperty("outcome");
        return new GraphicsSelectionAttempt(
            ReadBackend(element.GetProperty("backend")),
            ReadOptionalAdapter(element),
            ReadSelectionOutcome(outcome.GetProperty("kind")),
            ReadOptionalString(outcome, "detail"),
            ReadOptionalUInt64(outcome, "reported_backend_id")
        );
    }

    private static GraphicsSelectionAdapter? ReadOptionalAdapter(JsonElement element)
    {
        if (!element.TryGetProperty("adapter", out JsonElement adapter) || adapter.ValueKind == JsonValueKind.Null)
        {
            return null;
        }
        return new GraphicsSelectionAdapter(
            adapter.GetProperty("backend_id").GetUInt64(),
            adapter.GetProperty("backend_adapter_index").GetUInt32(),
            ReadRequiredString(adapter, "name"),
            ReadDeviceClass(adapter.GetProperty("device_class")),
            ReadFact(adapter.GetProperty("address_space"), ReadAddressSpace),
            ReadFact(adapter.GetProperty("power_class"), ReadPowerClass)
        );
    }

    private static GraphicsFact<T> ReadFact<T>(JsonElement element, Func<JsonElement, T> readValue)
    {
        GraphicsFactQuality quality = ReadFactQuality(element.GetProperty("quality"));
        if (quality == GraphicsFactQuality.Unavailable)
            return new GraphicsFact<T>(quality, default!);
        return new GraphicsFact<T>(quality, readValue(element.GetProperty("value")));
    }

    private static GraphicsDeviceClass ReadDeviceClass(JsonElement element) =>
        element.GetString() switch
        {
            "integrated" => GraphicsDeviceClass.Integrated,
            "discrete" => GraphicsDeviceClass.Discrete,
            "external" => GraphicsDeviceClass.External,
            "virtual" => GraphicsDeviceClass.Virtual,
            "software" => GraphicsDeviceClass.Software,
            "other" => GraphicsDeviceClass.Other,
            "unknown" => GraphicsDeviceClass.Unknown,
            string value => throw new InvalidDataException($"Unknown graphics device class '{value}'."),
            null => throw new InvalidDataException("Graphics device class is null."),
        };

    private static GraphicsAddressSpace ReadAddressSpace(JsonElement element) =>
        element.GetString() switch
        {
            "unified" => GraphicsAddressSpace.Unified,
            "separate" => GraphicsAddressSpace.Separate,
            "mixed" => GraphicsAddressSpace.Mixed,
            "unknown" => GraphicsAddressSpace.Unknown,
            string value => throw new InvalidDataException($"Unknown graphics address space '{value}'."),
            null => throw new InvalidDataException("Graphics address space is null."),
        };

    private static GraphicsPowerClass ReadPowerClass(JsonElement element) =>
        element.GetString() switch
        {
            "efficiency" => GraphicsPowerClass.Efficiency,
            "balanced" => GraphicsPowerClass.Balanced,
            "performance" => GraphicsPowerClass.Performance,
            "variable" => GraphicsPowerClass.Variable,
            "unknown" => GraphicsPowerClass.Unknown,
            string value => throw new InvalidDataException($"Unknown graphics power class '{value}'."),
            null => throw new InvalidDataException("Graphics power class is null."),
        };

    private static GraphicsFactQuality ReadFactQuality(JsonElement element) =>
        element.GetString() switch
        {
            "exact" => GraphicsFactQuality.Exact,
            "estimated" => GraphicsFactQuality.Estimated,
            "inferred" => GraphicsFactQuality.Inferred,
            "unavailable" => GraphicsFactQuality.Unavailable,
            string value => throw new InvalidDataException($"Unknown graphics fact quality '{value}'."),
            null => throw new InvalidDataException("Graphics fact quality is null."),
        };

    private static GraphicsSelectionOutcome ReadSelectionOutcome(JsonElement element) =>
        element.GetString() switch
        {
            "enumeration_failed" => GraphicsSelectionOutcome.EnumerationFailed,
            "backend_identity_mismatch" => GraphicsSelectionOutcome.BackendIdentityMismatch,
            "rejected_by_software_policy" => GraphicsSelectionOutcome.RejectedBySoftwarePolicy,
            "missing_requirements" => GraphicsSelectionOutcome.MissingRequirements,
            "open_failed" => GraphicsSelectionOutcome.OpenFailed,
            "selected" => GraphicsSelectionOutcome.Selected,
            string value => throw new InvalidDataException($"Unknown graphics selection outcome '{value}'."),
            null => throw new InvalidDataException("Graphics selection outcome is null."),
        };

    private static uint UInt32(JsonElement element, string name) => element.GetProperty(name).GetUInt32();

    private static ulong UInt64(JsonElement element, string name) => element.GetProperty(name).GetUInt64();

    private static uint? ReadOptionalUInt32(JsonElement element, string name) =>
        element.TryGetProperty(name, out JsonElement value) && value.ValueKind != JsonValueKind.Null
            ? value.GetUInt32()
            : null;

    private static ulong? ReadOptionalUInt64(JsonElement element, string name) =>
        element.TryGetProperty(name, out JsonElement value) && value.ValueKind != JsonValueKind.Null
            ? value.GetUInt64()
            : null;

    private static string? ReadOptionalString(JsonElement element, string name) =>
        element.TryGetProperty(name, out JsonElement value) && value.ValueKind != JsonValueKind.Null
            ? value.GetString()
            : null;

    private static string ReadRequiredString(JsonElement element, string name) =>
        element.GetProperty(name).GetString() ?? throw new InvalidDataException($"Graphics field '{name}' is null.");

    private static T[] ReadArray<T>(JsonElement element, Func<JsonElement, T> read)
    {
        var values = new T[element.GetArrayLength()];
        int index = 0;
        foreach (JsonElement item in element.EnumerateArray())
            values[index++] = read(item);
        return values;
    }

    private static uint[] ReadUInt32Array(JsonElement element) => ReadArray(element, static value => value.GetUInt32());
}
