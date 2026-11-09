use crate::{Out, out_value};

#[test]
fn write_fills_the_slot_and_reports_it() {
    let mut value = 7u32;
    let out = Out::from(&mut value);
    assert!(!out.is_null());
    assert!(out.write(42));
    assert_eq!(value, 42);
}

#[test]
fn a_null_output_takes_no_value() {
    let out = Out::<u64>::null();
    assert!(out.is_null());
    assert!(!out.write(42));
}

#[test]
fn out_value_returns_the_written_value_and_the_call_result() {
    let read = out_value(|out: Out<'_, [f32; 4]>| out.write([1.0, 2.0, 3.0, 4.0]));
    assert_eq!(read, (true, [1.0, 2.0, 3.0, 4.0]));
}

#[test]
fn out_value_keeps_the_default_when_the_call_writes_nothing() {
    let read = out_value(|out: Out<'_, u64>| out.is_null());
    assert_eq!(read, (false, 0));
}

#[test]
fn an_output_crosses_the_c_abi_as_a_pointer() {
    extern "C" fn fill(out: Out<'_, u16>) -> bool {
        out.write(0xACAC)
    }
    // SAFETY: `fill` takes `Out<'_, u16>`, which is `repr(transparent)` over
    // `Option<&mut MaybeUninit<u16>>`, so it has the C ABI of `*mut u16`.
    let raw: extern "C" fn(*mut u16) -> bool =
        unsafe { core::mem::transmute(fill as extern "C" fn(Out<'_, u16>) -> bool) };
    let mut value = 0u16;
    assert!(raw(&raw mut value));
    assert_eq!(value, 0xACAC);
    assert!(!raw(core::ptr::null_mut()));
}
