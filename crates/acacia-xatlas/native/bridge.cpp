#include "xatlas.h"
#include <memory>

struct AcaciaAtlasInfo {
    uint32_t vertex_count;
    uint32_t index_count;
    uint32_t width;
    uint32_t height;
};

extern "C" int acacia_xatlas_generate(const float *positions, uint32_t vertex_count,
    const uint32_t *indices, uint32_t index_count, uint32_t padding,
    uint32_t resolution, void **result, AcaciaAtlasInfo *info)
{
    std::unique_ptr<xatlas::Atlas, decltype(&xatlas::Destroy)> atlas(xatlas::Create(), xatlas::Destroy);
    if (!atlas)
        return 1;
    xatlas::MeshDecl mesh;
    mesh.vertexPositionData = positions;
    mesh.vertexCount = vertex_count;
    mesh.vertexPositionStride = sizeof(float) * 3;
    mesh.indexData = indices;
    mesh.indexCount = index_count;
    mesh.indexFormat = xatlas::IndexFormat::UInt32;
    if (xatlas::AddMesh(atlas.get(), mesh) != xatlas::AddMeshError::Success)
        return 1;
    xatlas::ChartOptions charts;
    xatlas::PackOptions pack;
    pack.padding = padding;
    pack.resolution = resolution;
    pack.bruteForce = true;
    xatlas::Generate(atlas.get(), charts, pack);
    // Estimate density once, then pack at the requested texel resolution.
    // Reduce density in a bounded, fixed order until one atlas holds all charts.
    pack.texelsPerUnit = atlas->texelsPerUnit;
    for (uint32_t attempt = 0; attempt < 32; ++attempt) {
        xatlas::PackCharts(atlas.get(), pack);
        if (atlas->atlasCount == 1)
            break;
        pack.texelsPerUnit *= 0.5f;
    }
    if (atlas->meshCount != 1 || atlas->atlasCount != 1 || !atlas->width || !atlas->height)
        return 2;
    const auto &output = atlas->meshes[0];
    *info = {output.vertexCount, output.indexCount, atlas->width, atlas->height};
    *result = atlas.release();
    return 0;
}

extern "C" void acacia_xatlas_copy(const void *handle, float *uvs,
    uint32_t *vertex_sources, uint32_t *indices)
{
    const auto &atlas = *static_cast<const xatlas::Atlas *>(handle);
    const auto &mesh = atlas.meshes[0];
    for (uint32_t i = 0; i < mesh.vertexCount; ++i) {
        const auto &vertex = mesh.vertexArray[i];
        uvs[i * 2] = vertex.atlasIndex < 0 ? 0.0f : vertex.uv[0];
        uvs[i * 2 + 1] = vertex.atlasIndex < 0 ? 0.0f : vertex.uv[1];
        vertex_sources[i] = vertex.xref;
    }
    for (uint32_t i = 0; i < mesh.indexCount; ++i)
        indices[i] = mesh.indexArray[i];
}

extern "C" void acacia_xatlas_destroy(void *handle)
{
    xatlas::Destroy(static_cast<xatlas::Atlas *>(handle));
}
