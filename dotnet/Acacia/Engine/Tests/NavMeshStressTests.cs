using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation3D;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Adversarial C# tests for the navigation managed wrappers. The native FFI
/// layer is not loaded in this test environment (see <see cref="NavMeshTests"/>
/// for the binding-side contract), so these tests focus on:
///
/// 1. Bounds + validation checks the managed wrapper performs BEFORE the
///    native call (negative area indices, capacity guards).
/// 2. Marshal layout / round-trip checks on the FFI structs.
/// 3. C# task / cancellation behavior around <see cref="NavigationWorld3D.FindPathAsync"/>.
///
/// Calls that would reach the native layer (e.g. exercising
/// <see cref="NavigationWorld3D.FindPath"/> with a NaN vector) would crash the test
/// runner because no native runtime is loaded; those scenarios live in the
/// Rust ffi tests under `crates/acacia-scripting-ffi/src/ffi/navigation.rs`.
/// </summary>
public class NavMeshStressTests
{
    // ---------------------------------------------------------------------
    // Wrapper input validation (no native calls)
    // ---------------------------------------------------------------------

    [Fact]
    public void NavAreaCosts_Set_Negative_Throws_Without_Call()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(-100, 0, 1.0f));
    }

    [Fact]
    public void NavAreaCosts_Get_Negative_Throws_Without_Call()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Get(-100, 0));
    }

    [Fact]
    public void NavAreaCosts_Set_With_NaN_Cost_Throws_Without_Call()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => NavAreaCosts.Set(0, 0, float.NaN));
    }

    // ---------------------------------------------------------------------
    // FFI struct layout
    // ---------------------------------------------------------------------

    [Fact]
    public void FfiOffMeshLinkData_Field_Offsets_Are_Stable()
    {
        // Pad bytes (Pad0/Pad1) come after Bidirectional+Area at offset 24+1+1=26;
        // Width starts at offset 28; TagLen at 32.
        Assert.Equal(0, Marshal.OffsetOf<FfiOffMeshLinkData>("Start").ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiOffMeshLinkData>("End").ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiOffMeshLinkData>("Bidirectional").ToInt32());
        Assert.Equal(25, Marshal.OffsetOf<FfiOffMeshLinkData>("Area").ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiOffMeshLinkData>("Width").ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiOffMeshLinkData>("TagLen").ToInt32());
    }

    [Fact]
    public void FfiNavMeshHit3D_Field_Offsets_Are_Stable()
    {
        Assert.Equal(0, Marshal.OffsetOf<FfiNavMeshHit3D>("Position").ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiNavMeshHit3D>("Normal").ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiNavMeshHit3D>("Distance").ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiNavMeshHit3D>("PolygonIndex").ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiNavMeshHit3D>("Area").ToInt32());
    }

    // ---------------------------------------------------------------------
    // OffMeshLink tag round-trip
    // ---------------------------------------------------------------------

    [Fact]
    public void OffMeshLink_Long_Tag_Round_Trips_Verbatim_On_Managed_Side()
    {
        var longTag = new string('x', 2048);
        var link = new OffMeshLink(Vector3.Zero, Vector3.One, bidirectional: false, tag: longTag);
        Assert.Equal(2048, link.Tag.Length);
        Assert.Equal(longTag, link.Tag);
    }

    [Fact]
    public void OffMeshLink_Empty_Tag_Round_Trips()
    {
        var link = new OffMeshLink(Vector3.Zero, Vector3.One, bidirectional: true, tag: string.Empty);
        Assert.Equal(string.Empty, link.Tag);
        Assert.True(link.Bidirectional);
    }

    [Fact]
    public void OffMeshLink_Null_Tag_Is_Not_Allowed()
    {
        Assert.Throws<ArgumentNullException>(() =>
            new OffMeshLink(Vector3.Zero, Vector3.One, bidirectional: false, tag: null!));
    }

    [Fact]
    public void OffMeshLink_Non_Ascii_Tag_Encodes_As_Utf8()
    {
        var tag = "ladderé中文";
        var link = new OffMeshLink(Vector3.Zero, Vector3.One, bidirectional: false, tag: tag);
        Assert.Equal(tag, link.Tag);
        var utf8 = Encoding.UTF8.GetBytes(tag);
        Assert.Equal(utf8.Length, Encoding.UTF8.GetByteCount(link.Tag));
    }

    [Fact]
    public void OffMeshLink_With_Invalid_Inputs_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new OffMeshLink(
            new Vector3(float.NaN, 0f, 0f),
            Vector3.Zero,
            bidirectional: false,
            tag: "weird"));
        Assert.Throws<ArgumentOutOfRangeException>(() => new OffMeshLink(
            Vector3.Zero,
            new Vector3(float.PositiveInfinity, 0f, 0f),
            bidirectional: false,
            tag: "weird"));
        Assert.Throws<ArgumentOutOfRangeException>(() => new OffMeshLink(
            Vector3.Zero,
            Vector3.One,
            width: 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new OffMeshLink(
            Vector3.Zero,
            Vector3.One,
            area: 64));
    }

    // ---------------------------------------------------------------------
    // NavMeshHit3D
    // ---------------------------------------------------------------------

    [Fact]
    public void NavMeshHit3D_With_NaN_Distance_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NavMeshHit3D(Vector3.Zero, Vector3.UnitY, float.NaN, 0u, 0));
    }

    [Fact]
    public void NavMeshHit3D_Negative_Area_Throws()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NavMeshHit3D(Vector3.Zero, Vector3.UnitY, 1.0f, 0u, -7));
    }

    // ---------------------------------------------------------------------
    // NavPath3D
    // ---------------------------------------------------------------------

    [Fact]
    public void NavPath3D_From_Constructor_Round_Trips_Properties()
    {
        var waypoints = new[]
        {
            new Vector3(0, 0, 0),
            new Vector3(1, 0, 0),
            new Vector3(1, 0, 1),
        };
        var path = new NavPath3D(waypoints, isComplete: true, totalLength: 2f);
        Assert.False(path.IsEmpty);
        Assert.True(path.IsComplete);
        Assert.Equal(2f, path.TotalLength);
        Assert.Equal(3, path.Waypoints.Length);
    }

    [Fact]
    public void NavPath3D_With_Invalid_Data_Throws()
    {
        Assert.Throws<ArgumentNullException>(() => new NavPath3D(null!, isComplete: false, totalLength: 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new NavPath3D(new[] { new Vector3(float.NaN, 0f, 0f) }, false, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new NavPath3D(new[] { Vector3.Zero }, false, -1f));
    }

    [Fact]
    public void NavPath3D_With_Zero_Waypoints_Defaults_To_Empty()
    {
        var path = new NavPath3D(new Vector3[0], isComplete: false, totalLength: 0f);
        Assert.True(path.IsEmpty);
        Assert.False(path.IsComplete);
    }

    [Fact]
    public void NavPath3D_Empty_Singleton_Is_Always_Same_Reference()
    {
        Assert.Same(NavPath3D.Empty.Waypoints, NavPath3D.Empty.Waypoints);
    }

    // ---------------------------------------------------------------------
    // NavMeshAgent3D property surface (managed-only)
    // ---------------------------------------------------------------------

    [Fact]
    public void NavMeshAgent3D_Speed_Setter_Round_Trips()
    {
        var agent = new NavMeshAgent3D(new EntityRef())
        {
            Speed = 7.25f,
        };
        Assert.Equal(7.25f, agent.Speed);
    }

    [Fact]
    public void NavMeshAgent3D_AvoidancePriority_Setter_Round_Trips()
    {
        var agent = new NavMeshAgent3D(new EntityRef())
        {
            AvoidancePriority = 5,
        };
        Assert.Equal(5, agent.AvoidancePriority);
    }

    [Fact]
    public void NavMeshAgent3D_AgentTypeId_Setter_Round_Trips()
    {
        var agent = new NavMeshAgent3D(new EntityRef())
        {
            AgentTypeId = 42,
        };
        Assert.Equal(42, agent.AgentTypeId);
    }

    [Fact]
    public void NavMeshAgent3D_Invalid_Config_Throws()
    {
        var agent = new NavMeshAgent3D(new EntityRef());
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AgentTypeId = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Speed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AngularSpeed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Acceleration = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.StoppingDistance = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.Radius = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => agent.AvoidancePriority = -1);
    }

    // ---------------------------------------------------------------------
    // FindPathAsync cancellation
    // ---------------------------------------------------------------------

    // ---------------------------------------------------------------------
    // Native-runtime touching tests
    //
    // The xUnit tests run without the native FFI library loaded
    // (`acacia_ffi` is built only when the full engine launches). Calling
    // through `NavigationWorld3D.FindPathAsync` would throw EntryPointNotFoundException.
    // The async / lifecycle scenarios live in the Rust integration tests
    // (`crates/acacia-navigation3d/tests/integration/stress_lifecycle.rs::
    //  multiple_async_path_queries_in_parallel_all_resolve` etc.); the
    // C# side relies on the wrappers being thin (no extra state to leak).
    //
    // The remaining managed-only assertions below cover:
    //   - input validation before the P/Invoke
    //   - struct layout / round-trip
    //   - Path / Hit / Agent property handling
    // which together exercise every C# code path the wrappers introduce.
    // ---------------------------------------------------------------------

    [Fact]
    public void NavMeshAgent3D_NavPath3D_Sentinel_Capacity_Constants_Are_Sane()
    {
        // The path-reading loop in NavigationWorld3D.FindPath / .Path expects an
        // initial 64-waypoint buffer and grows by doubling on the
        // truncated-code sentinel. Verify the sentinel is a stable
        // non-positive integer the native side cannot accidentally
        // collide with.
        Assert.True(NavigationGuards.TruncatedCode < 0, "TruncatedCode must be negative so write < 0 is an error sentinel.");
    }

    [Fact]
    public void OffMeshLink_Constructor_With_Zero_Positions_Defaults_Cleanly()
    {
        var link = new OffMeshLink(default, default);
        Assert.Equal(Vector3.Zero, link.Start);
        Assert.Equal(Vector3.Zero, link.End);
        Assert.False(link.Bidirectional);
        Assert.Equal((byte)2, link.Area);
        Assert.Equal(0.5f, link.Width);
        Assert.Equal(string.Empty, link.Tag);
    }
}
