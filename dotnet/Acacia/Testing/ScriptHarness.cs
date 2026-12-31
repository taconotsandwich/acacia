using System.Runtime.Versioning;

namespace Acacia.Testing;

/// <summary>
/// A world that attaches C# scripts and drives their callbacks for a test under
/// <c>dotnet test</c>, with no host, scene or renderer.
/// </summary>
/// <remarks>
/// A frame pass runs the engine's own lifecycle graph for its phase: a callback whose
/// access the weaver declared runs as its schedule node, with no world access, and every
/// other callback runs with the world, as in a game. An engine call that a declared
/// callback makes therefore fails here as it fails in the game.
/// <para>
/// The frame count starts at zero and the clock moves only when a pass runs:
/// <see cref="Update"/> advances it by the delta time and <see cref="FixedUpdate"/> by the
/// fixed delta time, both the engine's default fixed timestep until a test sets them. Every
/// method that runs script code throws after its pass when a callback of a script the test
/// attached threw, naming the script, the callback and the node, with the exceptions the
/// callbacks threw inside.
/// </para>
/// <para>
/// The constructor registers the game's scripts with the world through the registration
/// the source generator wrote into the game, so a test attaches them with no registration
/// of its own. That registration reads the field map the build stages beside the game
/// assembly.
/// </para>
/// <para>
/// The harness binds its world to the thread that made it: use it from that thread, and
/// dispose it before making another there.
/// </para>
/// <para>
/// Only an engine library built for tests carries the harness. A player's library has none,
/// and the constructor throws <see cref="EntryPointNotFoundException"/> there. An install
/// ships one, and a test assembly the Acacia SDK builds names it in its runtime
/// configuration as <c>Acacia.Testing.TestRuntimeLibrary</c>; the constructor then resolves
/// the engine's exports to it.
/// </para>
/// <para>
/// A browser engine has no harness. A browser build of this assembly keeps the type so
/// that a test naming it compiles, and its constructor and every method throw
/// <see cref="PlatformNotSupportedException"/>.
/// </para>
/// </remarks>
[UnsupportedOSPlatform("browser")]
public sealed partial class ScriptHarness : IDisposable { }
