using Acacia.Engine;

namespace ScriptTestAssembly;

public readonly struct SchemeChangeSignal { }

public partial class SchemeSubscriberScript : AcaciaScript, IAwake, IUpdate, IHandle<SchemeChangeSignal>
{
    public int Trace;
    public int UpdateCount;
    private bool _recordedAction;
    private int _trace;

    public void Awake()
    {
        Input.SchemeChanged += change => Record(
            change.Current == ControlSchemes.Gamepad ? 1
            : change.Current == ControlSchemes.Touch ? 2
            : change.Current == ControlSchemes.KeyboardMouse ? 3
            : 9);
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

    public void Handle(SchemeChangeSignal _) => Input.SetScheme(ControlSchemes.Gamepad);

    public void Update()
    {
        UpdateCount++;
        if (UpdateCount == 1)
        {
            Input.SetScheme(ControlSchemes.Gamepad);
            Input.SetScheme(ControlSchemes.Touch);
            Events.Send(new SchemeChangeSignal());
        }
    }
}
