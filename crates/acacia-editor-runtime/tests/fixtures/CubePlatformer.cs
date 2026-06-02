// A minimal side-view 3D cube platformer that runs in the acacia headless play
// backend. The agent drives it with the editor's SendInput route (a virtual
// keyboard): the script reads the normal Keyboard API, applies fixed-step
// gravity + AABB collision against a small hand-authored level, and republishes
// the player position to BOTH its node Transform (so a RenderFrame screenshot
// shows the cube move) and public fields (so PlayStateSnapshot reads the state).
//
// Side view: X is left/right, Y is up (gravity), Z is fixed at 0; the scene
// camera looks down -Z. Move with ArrowLeft/ArrowRight, jump with Space.
//
// Declared in the global namespace so the simple class name "CubePlatformer"
// equals its fully-qualified name, matching the scene
// [node.scripts.CubePlatformer] key and the field-map lookup the headless
// input/snapshot paths use.

using System.Numerics;
using Acacia.Engine;

public sealed partial class CubePlatformer : AcaciaScript3D, IStart, IUpdate
{
    // ---- Public state (read back via PlayStateSnapshot) --------------------

    /// Player center in world units; mirrors the node Transform each tick.
    public float PlayerX = 0f;
    public float PlayerY = 0f;

    /// True while the player is resting on a platform.
    public bool Grounded = false;

    /// "playing" until the goal is reached, then "won" (latched: game over).
    public string Status = "playing";

    /// Times the player fell off the level and respawned at the start.
    public int FallCount = 0;

    /// Jumps performed (a simple input-feedback counter).
    public int JumpCount = 0;

    // ---- Tuning ------------------------------------------------------------

    // Each StepFrame is one fixed tick. Headless Time.DeltaTime is wall-clock
    // (non-deterministic across runs), so we integrate with a fixed dt for
    // reproducibility: the agent advances time by stepping.
    private const float Dt = 1f / 60f;
    private const float MoveSpeed = 4f; // units / second (horizontal)
    private const float Gravity = -20f; // units / second^2
    private const float JumpSpeed = 8f; // units / second (initial, upward)
    private const float HalfSize = 0.5f; // player is a 1x1x1 cube
    private const float FallLimit = -6f; // fall below this -> respawn

    // Start pose, also the respawn point.
    private const float StartX = -4f;
    private const float StartY = 1.5f;

    // ---- Level: solid platform bars (the collision source of truth) --------
    // Each row is { centerX, centerY, halfWidth, halfHeight }. The demo scene
    // mirrors each as a cube node at (centerX, centerY, 0) scaled
    // (2*halfWidth, 2*halfHeight, 1), so the render matches collision exactly.
    // Bars overlap in X and step up by 0.5, forming a climbable staircase with
    // no pits along the rightward path to the goal.
    private static readonly float[][] Platforms =
    {
        new[] { -4.0f, 0.0f, 3.0f, 0.25f }, // P0 ground / start  x[-7,-1] top 0.25
        new[] { -1.0f, 0.5f, 2.0f, 0.25f }, // P1                 x[-3, 1] top 0.75
        new[] { 2.0f, 1.0f, 2.0f, 0.25f }, //  P2                 x[ 0, 4] top 1.25
        new[] { 5.0f, 1.5f, 2.0f, 0.25f }, //  P3                 x[ 3, 7] top 1.75
        new[] { 8.0f, 2.0f, 2.0f, 0.25f }, //  P4 goal platform   x[ 6,10] top 2.25
    };

    // Goal zone (AABB) atop the last platform: overlap it to win.
    private const float GoalMinX = 7.0f;
    private const float GoalMaxX = 10.0f;
    private const float GoalMinY = 2.25f;
    private const float GoalMaxY = 4.0f;

    // ---- Runtime state -----------------------------------------------------

    private float _x, _y; // player center
    private float _vx, _vy; // velocity
    private bool _initialized;
    private bool _spaceHeldLastTick;

    public void Start() => EnsureInit();

    public void Update()
    {
        EnsureInit();
        if (Status == "won")
        {
            Publish();
            return; // game over: ignore further input
        }

        bool left = Keyboard.Current.IsPressed(Key.ArrowLeft);
        bool right = Keyboard.Current.IsPressed(Key.ArrowRight);
        bool space = Keyboard.Current.IsPressed(Key.Space);

        // Horizontal intent (recomputed from input each tick).
        _vx = 0f;
        if (left)
            _vx -= MoveSpeed;
        if (right)
            _vx += MoveSpeed;

        // Jump on a *fresh* Space press while grounded. The in-script edge means
        // a held key cannot multi-jump and the result is independent of however
        // the host delivers key edges.
        if (Grounded && space && !_spaceHeldLastTick)
        {
            _vy = JumpSpeed;
            Grounded = false;
            JumpCount++;
            Debug.LogError($"jump #{JumpCount} from x={_x:0.0} y={_y:0.0}");
        }
        _spaceHeldLastTick = space;

        // Gravity.
        _vy += Gravity * Dt;

        // Integrate and resolve one axis at a time so walls block horizontal
        // motion and floors/ceilings block vertical motion independently.
        bool wasGrounded = Grounded;
        _x += _vx * Dt;
        ResolveAxisX();
        _y += _vy * Dt;
        ResolveAxisY();

        if (!wasGrounded && Grounded)
            Debug.LogError($"landed at x={_x:0.0} y={_y:0.0}");

        // Fell off the world -> respawn at the start.
        if (_y < FallLimit)
        {
            FallCount++;
            Debug.LogError($"fell off (#{FallCount}) -> respawn at start");
            Respawn();
        }

        // Reached the goal?
        if (Overlaps(GoalMinX, GoalMaxX, GoalMinY, GoalMaxY))
        {
            Status = "won";
            Debug.LogError($"reached the goal at x={_x:0.0} y={_y:0.0} -- you win!");
        }

        Publish();
    }

    // ---- Collision (separated-axis AABB) -----------------------------------

    // After moving in X: if the player overlaps a platform, push it out to the
    // side it came from and stop horizontal motion (a wall).
    private void ResolveAxisX()
    {
        foreach (var p in Platforms)
        {
            if (!PlayerOverlaps(p))
                continue;
            float minX = p[0] - p[2];
            float maxX = p[0] + p[2];
            if (_vx > 0f)
                _x = minX - HalfSize; // moving right: stop at the left face
            else if (_vx < 0f)
                _x = maxX + HalfSize; // moving left: stop at the right face
            _vx = 0f;
        }
    }

    // After moving in Y: landing on top sets Grounded; bumping a ceiling stops
    // upward motion. Grounded is recomputed every tick.
    private void ResolveAxisY()
    {
        Grounded = false;
        foreach (var p in Platforms)
        {
            if (!PlayerOverlaps(p))
                continue;
            float minY = p[1] - p[3];
            float maxY = p[1] + p[3];
            if (_vy <= 0f)
            {
                _y = maxY + HalfSize; // land on top
                Grounded = true;
            }
            else
            {
                _y = minY - HalfSize; // hit the underside
            }
            _vy = 0f;
        }
    }

    private bool PlayerOverlaps(float[] p) =>
        Overlaps(p[0] - p[2], p[0] + p[2], p[1] - p[3], p[1] + p[3]);

    private bool Overlaps(float minX, float maxX, float minY, float maxY) =>
        _x + HalfSize > minX
        && _x - HalfSize < maxX
        && _y + HalfSize > minY
        && _y - HalfSize < maxY;

    // ---- Helpers -----------------------------------------------------------

    private void EnsureInit()
    {
        if (_initialized)
            return;
        _initialized = true;
        Respawn();
        Debug.LogError($"CubePlatformer ready at x={_x:0.0} y={_y:0.0}");
    }

    private void Respawn()
    {
        _x = StartX;
        _y = StartY;
        _vx = 0f;
        _vy = 0f;
        Grounded = false;
        Publish();
    }

    private void Publish()
    {
        PlayerX = _x;
        PlayerY = _y;
        Transform3D.LocalPosition = new Vector3(_x, _y, 0f);
    }
}
