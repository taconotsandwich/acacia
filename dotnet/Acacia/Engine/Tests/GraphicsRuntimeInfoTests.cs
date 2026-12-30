using System.Text;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class GraphicsRuntimeInfoTests
{
    [Fact]
    public void SnapshotParserPreservesIndependentTopologyAndCapabilities()
    {
        const string json = """
            {
              "active_backend":{"id":2,"name":"metal"},
              "adapter":{
                "backend_id":2,
                "backend_adapter_index":3,
                "name":"External Unified GPU",
                "vendor_id":42,
                "device_id":null,
                "driver":"Metal registry 0x7",
                "device_class":"external",
                "address_space":{"quality":"exact","value":"unified"},
                "power_class":{"quality":"inferred","value":"variable"},
                "removable":{"quality":"exact","value":true},
                "headless":{"quality":"unavailable"},
                "queues":[{"family_index":0,"queue_count":1,"capability_bits":15}],
                "memory_heaps":[{
                  "index":0,
                  "property_bits":7,
                  "budget_bytes":{"quality":"estimated","value":4096},
                  "used_bytes":{"quality":"exact","value":1024}
                }],
                "capabilities":{
                  "feature_bits":8197,
                  "limits":{
                    "max_texture_dimension_1d":8192,
                    "max_texture_dimension_2d":8192,
                    "max_texture_dimension_3d":2048,
                    "max_texture_array_layers":256,
                    "max_bind_groups":8,
                    "max_bindings_per_bind_group":1000,
                    "max_binding_array_sampled_image_elements_per_shader_stage":200,
                    "max_binding_array_storage_image_elements_per_shader_stage":16,
                    "max_binding_array_uniform_buffer_elements_per_shader_stage":180,
                    "max_binding_array_storage_buffer_elements_per_shader_stage":160,
                    "max_binding_array_sampler_elements_per_shader_stage":64,
                    "max_sampled_textures_per_shader_stage":64,
                    "max_samplers_per_shader_stage":16,
                    "max_storage_buffers_per_shader_stage":8,
                    "max_storage_textures_per_shader_stage":4,
                    "max_uniform_buffers_per_shader_stage":12,
                    "max_dynamic_uniform_buffers_per_pipeline_layout":8,
                    "max_dynamic_storage_buffers_per_pipeline_layout":4,
                    "max_uniform_buffer_binding_size":65536,
                    "max_storage_buffer_binding_size":134217728,
                    "min_uniform_buffer_offset_alignment":256,
                    "min_storage_buffer_offset_alignment":256,
                    "max_buffer_size":268435456,
                    "max_vertex_buffers":8,
                    "max_vertex_attributes":16,
                    "max_vertex_buffer_array_stride":2048,
                    "max_inter_stage_shader_components":60,
                    "max_inter_stage_shader_variables":15,
                    "max_color_attachments":8,
                    "max_color_attachment_bytes_per_sample":32,
                    "max_compute_workgroup_storage_size":16384,
                    "max_compute_workgroup_size":[256,256,64],
                    "max_compute_invocations_per_workgroup":256,
                    "max_compute_workgroups_per_dimension":65535,
                    "max_immediate_data_size":128,
                    "max_non_sampler_bindings":1000000,
                    "max_multiview_view_count":6
                  },
                  "formats":[{"format_code":21,"usage_bits":31,"feature_bits":67}],
                  "timestamp_period_picoseconds":{"quality":"estimated","value":1000}
                }
              },
              "selection_attempts":[{
                "backend":{"id":2,"name":"metal"},
                "adapter":{
                  "backend_id":2,
                  "backend_adapter_index":3,
                  "name":"External Unified GPU",
                  "device_class":"external",
                  "address_space":{"quality":"exact","value":"unified"},
                  "power_class":{"quality":"inferred","value":"variable"}
                },
                "outcome":{"kind":"selected"}
              }]
            }
            """;

        GraphicsRuntimeInfo info = GraphicsRuntimeInfoJson.Parse(Encoding.UTF8.GetBytes(json));

        Assert.Equal("metal", info.ActiveBackend.Name);
        Assert.Equal(GraphicsDeviceClass.External, info.Adapter.DeviceClass);
        Assert.Equal(GraphicsAddressSpace.Unified, info.Adapter.AddressSpace.Value);
        Assert.Equal(GraphicsFactQuality.Exact, info.Adapter.AddressSpace.Quality);
        Assert.Equal(GraphicsPowerClass.Variable, info.Adapter.PowerClass.Value);
        Assert.False(info.Adapter.Headless.IsAvailable);
        Assert.Throws<InvalidOperationException>(() =>
        {
            _ = info.Adapter.Headless.Value;
        });
        Assert.Equal(
            GraphicsQueueCapabilities.Graphics
                | GraphicsQueueCapabilities.Compute
                | GraphicsQueueCapabilities.Transfer
                | GraphicsQueueCapabilities.Present,
            Assert.Single(info.Adapter.Queues).Capabilities
        );
        Assert.Equal(8U, info.Adapter.Capabilities.Limits.MaxBindGroups);
        Assert.Equal(8U, info.Adapter.Capabilities.Limits.Device.MaxBindGroups);
        Assert.Equal(new uint[] { 256U, 256U, 64U }, info.Adapter.Capabilities.Limits.MaxComputeWorkgroupSize);
        Assert.Equal(256U, info.Adapter.Capabilities.Limits.Device.MaxComputeWorkgroupSizeX);
        Assert.Equal(256U, info.Adapter.Capabilities.Limits.Device.MaxComputeWorkgroupSizeY);
        Assert.Equal(64U, info.Adapter.Capabilities.Limits.Device.MaxComputeWorkgroupSizeZ);
        Assert.Equal(200U, info.Adapter.Capabilities.Limits.MaxBindingArraySampledImageElementsPerShaderStage);
        Assert.Equal(16U, info.Adapter.Capabilities.Limits.MaxBindingArrayStorageImageElementsPerShaderStage);
        Assert.Equal(180U, info.Adapter.Capabilities.Limits.MaxBindingArrayUniformBufferElementsPerShaderStage);
        Assert.Equal(160U, info.Adapter.Capabilities.Limits.MaxBindingArrayStorageBufferElementsPerShaderStage);
        Assert.Equal(64U, info.Adapter.Capabilities.Limits.MaxBindingArraySamplerElementsPerShaderStage);
        Assert.Equal(GraphicsTextureFormat.Rgba8Unorm, Assert.Single(info.Adapter.Capabilities.Formats).Format);
        Assert.Equal(GraphicsSelectionOutcome.Selected, Assert.Single(info.SelectionAttempts).Outcome);

        Assert.Throws<InvalidDataException>(() =>
            GraphicsRuntimeInfoJson.Parse(
                Encoding.UTF8.GetBytes(json.Replace("\"device_class\":\"external\"", "\"device_class\":\"future\""))
            )
        );
        Assert.Throws<InvalidDataException>(() =>
            GraphicsRuntimeInfoJson.Parse(
                Encoding.UTF8.GetBytes(
                    json.Replace(
                        "\"active_backend\":{\"id\":2,\"name\":\"metal\"}",
                        "\"active_backend\":{\"id\":2,\"name\":null}"
                    )
                )
            )
        );
    }
}
