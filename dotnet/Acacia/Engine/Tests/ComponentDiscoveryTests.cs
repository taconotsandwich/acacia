using System.ComponentModel;
using Xunit;

namespace Acacia.Engine.Tests;

public class ComponentDiscoveryTests
{
#pragma warning disable CS0414
    // Test fixture: Component subclass with all field variants.
    // Uses Component (not AcaciaScript) to avoid constructor side effects.
    internal class InspectorTestComponent : Component
    {
        public float PublicField = 5f;
        [SerializeField] private float _serializedPrivate = 10f;
        private float _plainPrivate = 0f;
        [NonSerialized] public float NonSerializedPublic = 0f;
        [HideInInspector] public float HiddenPublic = 0f;
        public readonly float ReadonlyField = 0f;
        public static float StaticField = 0f;
        public const float ConstField = 1f;

        // Property -- should NOT be discovered
        public float PropertyField { get; set; } = 3f;
    }

    // Test fixture: AcaciaData subclass with SerializeField support.
    internal class InspectorTestData : AcaciaData
    {
        public int PublicField = 42;
        [SerializeField] private int _serializedPrivate = 99;
        private int _plainPrivate = 0;
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    internal class HiddenEditorComponent : Component
    {
        public float PublicField = 1f;
    }
#pragma warning restore CS0414

    private static ComponentTypeInfo? FindType(string name)
    {
        var all = ComponentDiscovery.DiscoverComponentTypes();
        return all.Find(t => t.Name == name);
    }

    private static bool HasField(ComponentTypeInfo info, string fieldName)
    {
        return info.Fields.Any(f => f.Name == fieldName);
    }

    // --- Component field discovery ---

    [Fact]
    public void Discovery_Includes_PublicField()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.True(HasField(info, nameof(InspectorTestComponent.PublicField)));
    }

    [Fact]
    public void Discovery_Includes_SerializeField_Private()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.True(HasField(info, "_serializedPrivate"));
    }

    [Fact]
    public void Discovery_Excludes_Plain_Private()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.False(HasField(info, "_plainPrivate"));
    }

    [Fact]
    public void Discovery_Excludes_NonSerialized()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.False(HasField(info, nameof(InspectorTestComponent.NonSerializedPublic)));
    }

    [Fact]
    public void Discovery_Includes_HideInInspector_With_Attribute()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.True(HasField(info, nameof(InspectorTestComponent.HiddenPublic)));

        var field = info.Fields.First(f => f.Name == nameof(InspectorTestComponent.HiddenPublic));
        Assert.Contains(field.Attributes, a =>
        {
            var json = System.Text.Json.JsonSerializer.Serialize(a);
            return json.Contains("HideInInspector");
        });
    }

    [Fact]
    public void Discovery_Excludes_Readonly()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.False(HasField(info, nameof(InspectorTestComponent.ReadonlyField)));
    }

    [Fact]
    public void Discovery_Excludes_Static()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.False(HasField(info, nameof(InspectorTestComponent.StaticField)));
    }

    [Fact]
    public void Discovery_Excludes_Const()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.False(HasField(info, nameof(InspectorTestComponent.ConstField)));
    }

    [Fact]
    public void Discovery_Excludes_Properties()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        Assert.False(HasField(info, nameof(InspectorTestComponent.PropertyField)));
    }

    [Fact]
    public void Discovery_Excludes_EditorBrowsableNever_Component()
    {
        Assert.Null(FindType(nameof(HiddenEditorComponent)));
        Assert.Null(FindType(nameof(ParticleSystemRenderer3D)));
    }

    [Fact]
    public void Discovery_Excludes_Component_Base_Fields()
    {
        var info = FindType(nameof(InspectorTestComponent));
        Assert.NotNull(info);
        // Component base has Entity and transform accessors as properties, not fields,
        // but verify no infrastructure names leak through
        Assert.DoesNotContain(info.Fields, f => f.Name == "Entity");
        Assert.DoesNotContain(info.Fields, f => f.Name == "Transform");
    }

    // --- AcaciaData field discovery ---

    [Fact]
    public void DataDiscovery_Includes_PublicField()
    {
        var info = FindType(nameof(InspectorTestData));
        Assert.NotNull(info);
        Assert.True(HasField(info, nameof(InspectorTestData.PublicField)));
        Assert.Equal("AcaciaData", info.BaseClass);
    }

    [Fact]
    public void DataDiscovery_Includes_SerializeField_Private()
    {
        var info = FindType(nameof(InspectorTestData));
        Assert.NotNull(info);
        Assert.True(HasField(info, "_serializedPrivate"));
    }

    [Fact]
    public void DataDiscovery_Excludes_Plain_Private()
    {
        var info = FindType(nameof(InspectorTestData));
        Assert.NotNull(info);
        Assert.False(HasField(info, "_plainPrivate"));
    }
}
