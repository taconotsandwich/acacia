using Acacia.Engine;
using Acacia.Engine.Input;

namespace ScriptTestAssembly;

public partial class SchemeSubscriberScript : AcaciaScript, IAwake, IUpdate
{
    public int Trace;
    public int UpdateCount;
    private bool _recordedAction;
    private int _trace;

    public void Awake()
    {
        Input.PrimaryUser.SchemeChanged += RecordScheme;
        InputAction<bool> jump = JumpControls.For(Input.PrimaryUser).Gameplay.Jump;
        jump.Started += RecordAction;
        jump.Performed += RecordAction;
    }

    private void RecordAction(in InputActionContext<bool> context)
    {
        // Probe ordering independently of the phase rules owned by input-core.
        if (_recordedAction)
            return;
        _recordedAction = true;
        Record(4);
    }

    private void Record(int digit)
    {
        _trace = _trace * 10 + digit;
        Trace = _trace;
    }

    private void RecordScheme(in ControlSchemeChanged change) => Record(
        change.Current == ControlSchemes.Gamepad ? 1
        : change.Current == ControlSchemes.Touch ? 2
        : change.Current == ControlSchemes.KeyboardMouse ? 3
        : 9);

    public void Update() => UpdateCount++;
}
