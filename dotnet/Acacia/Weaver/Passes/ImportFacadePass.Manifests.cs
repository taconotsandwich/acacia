using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace Acacia.Weaver.Passes;

public sealed partial class ImportFacadePass
{
    private const int ImportedManifestSchemaV1 = 1;

    private static string BuildImportedEcsManifest(IReadOnlyList<ScriptModel> models)
    {
        return JsonSerializer.Serialize(new
        {
            schemaVersion = ImportedManifestSchemaV1,
            referenceTypes = Array.Empty<object>(),
            types = models.OrderBy(model => model.FullName, StringComparer.Ordinal).Select(model => new
            {
                fullName = model.FullName,
                typeId = model.TypeId,
                fixedFields = Array.Empty<object>(),
                dynamicFields = Array.Empty<object>(),
                aggregateFields = Array.Empty<object>(),
            }),
        });
    }

    private static string BuildImportedBehaviorManifest(IReadOnlyList<ScriptModel> models)
    {
        return JsonSerializer.Serialize(new
        {
            schemaVersion = ImportedManifestSchemaV1,
            behaviors = models.OrderBy(model => model.FullName, StringComparer.Ordinal).Select(model => new
            {
                fullName = model.FullName,
                name = model.Type.Name,
                typeId = model.TypeId,
                callbackMask = model.CallbackMask,
                dimension = model.Dimension,
            }),
        });
    }

    private static string BuildImportedDescriptorManifest(IReadOnlyList<ScriptModel> models)
    {
        return JsonSerializer.Serialize(new
        {
            schemaVersion = ImportedManifestSchemaV1,
            components = models.OrderBy(model => model.FullName, StringComparer.Ordinal).Select(model =>
            {
                string key = "script://GameAssembly/" + model.FullName;
                return new
                {
                    id = DescriptorIdForKey(key),
                    key,
                    name = model.Type.Name,
                    displayName = model.Type.Name,
                    category = "scripting",
                    icon = model.Type.CustomAttributes.FirstOrDefault(attribute =>
                        attribute.AttributeType.FullName == "Acacia.Engine.IconAttribute")
                        ?.ConstructorArguments.FirstOrDefault().Value as string
                        ?? Acacia.Tooling.EditorIcons.Script,
                    dimension = Acacia.Tooling.ScriptDimensionContract.DescriptorDimension(model.Dimension),
                    classification = new
                    {
                        authoring = true,
                        runtimeOnly = false,
                        hidden = false,
                        serializable = true,
                        scriptVisible = true,
                    },
                    required = model.RequiredComponents.Select(required => new
                    {
                        id = DescriptorIdForKey(required.DescriptorKey),
                        key = required.DescriptorKey,
                    }),
                    fields = Array.Empty<object>(),
                };
            }),
        });
    }

    private static string DescriptorIdForKey(string key)
    {
        ReadOnlySpan<byte> descriptorNamespace =
        [
            0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
            0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
        ];
        byte[] name = Encoding.UTF8.GetBytes("acacia://descriptor/" + key);
        byte[] input = new byte[descriptorNamespace.Length + name.Length];
        descriptorNamespace.CopyTo(input);
        name.CopyTo(input.AsSpan(descriptorNamespace.Length));
        byte[] hash = SHA1.HashData(input);
        hash[6] = (byte)((hash[6] & 0x0f) | 0x50);
        hash[8] = (byte)((hash[8] & 0x3f) | 0x80);
        return string.Create(36, hash, static (span, bytes) =>
        {
            const string hex = "0123456789abcdef";
            int output = 0;
            for (int index = 0; index < 16; index++)
            {
                if (index is 4 or 6 or 8 or 10)
                    span[output++] = '-';
                span[output++] = hex[bytes[index] >> 4];
                span[output++] = hex[bytes[index] & 0x0f];
            }
        });
    }

    private static string DefaultDescriptorKeyForComponent(string name)
    {
        return name switch
        {
            "Transform3D" => "acacia.core.Transform3D",
            "Transform2D" => "acacia.core.Transform2D",
            "Camera3D" => "acacia.render3d.Camera3D",
            "MeshFilter3D" => "acacia.render3d.MeshFilter3D",
            "MeshRenderer3D" => "acacia.render3d.MeshRenderer3D",
            "SkinnedMeshRenderer3D" => "acacia.render3d.SkinnedMeshRenderer3D",
            "BillboardRenderer" => "acacia.render3d.BillboardRenderer",
            "Decal" => "acacia.render3d.Decal",
            "ParticleSystem3D" => "acacia.particles3d.ParticleSystem3D",
            "CpuParticleSystem3D" => "acacia.particles3d.CpuParticleSystem3D",
            "GpuParticleSystem3D" => "acacia.particles3d.GpuParticleSystem3D",
            "ParticleSystem2D" => "acacia.particles2d.ParticleSystem2D",
            "CpuParticleSystem2D" => "acacia.particles2d.CpuParticleSystem2D",
            "GpuParticleSystem2D" => "acacia.particles2d.GpuParticleSystem2D",
            "DirectionalLight3D" => "acacia.render3d.DirectionalLight3D",
            "PointLight3D" => "acacia.render3d.PointLight3D",
            "SpotLight3D" => "acacia.render3d.SpotLight3D",
            "LineRenderer3D" => "acacia.render3d.LineRenderer3D",
            "TrailRenderer3D" => "acacia.render3d.TrailRenderer3D",
            "WaterSurface" => "acacia.water.WaterSurface",
            "Buoyancy" => "acacia.water.Buoyancy",
            "Animator3D" => "acacia.animation.Animator3D",
            "Camera2D" => "acacia.render2d.Camera2D",
            "SpriteRenderer" => "acacia.render2d.SpriteRenderer",
            "Animator2D" => "acacia.animation.Animator2D",
            "Cloth" => "acacia.cloth.Cloth",
            "Atmosphere" => "acacia.environment.Atmosphere",
            "SkyCubemap" => "acacia.environment.SkyCubemap",
            "VolumetricClouds" => "acacia.environment.VolumetricClouds",
            "BoxCollider3D" or "SphereCollider3D" or "CapsuleCollider3D" or
                "CylinderCollider3D" or "ConeCollider3D" or "MeshCollider3D" or
                "HeightfieldCollider3D" or "Collider3D" => "acacia.physics3d.Collider3D",
            "Rigidbody3D" => "acacia.physics3d.Rigidbody3D",
            "CharacterController3D" => "acacia.physics3d.CharacterController3D",
            "Rigidbody2D" => "acacia.physics2d.Rigidbody2D",
            "CircleCollider2D" or "BoxCollider2D" or "CapsuleCollider2D" or
                "PolygonCollider2D" or "EdgeCollider2D" or "Collider2D" =>
                "acacia.physics2d.Collider2D",
            "CharacterController2D" => "acacia.physics2d.CharacterController2D",
            "PointLight2D" => "acacia.render2d.PointLight2D",
            "DirectionalLight2D" => "acacia.render2d.DirectionalLight2D",
            "AmbientLight2D" => "acacia.render2d.AmbientLight2D",
            "ShadowCaster2D" => "acacia.render2d.ShadowCaster2D",
            "AudioSource3D" => "acacia.audio.AudioSource3D",
            "AudioListener3D" => "acacia.audio.AudioListener3D",
            "AudioSource2D" => "acacia.audio.AudioSource2D",
            "AudioListener2D" => "acacia.audio.AudioListener2D",
            "UICanvas" => "acacia.ui.Canvas",
            "NavMeshAgent3D" => "acacia.navigation3d.NavMeshAgent3D",
            "NavMeshSurface3D" => "acacia.navigation3d.NavMeshSurface3D",
            "NavMeshObstacle3D" => "acacia.navigation3d.NavMeshObstacle3D",
            _ when name.Contains("://") || name.StartsWith("acacia.", StringComparison.Ordinal) =>
                name,
            _ => "acacia.component." + name,
        };
    }

}
