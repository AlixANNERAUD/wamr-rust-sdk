extern crate std;

use super::*;
use alloc::{vec, vec::Vec};
use std::sync::{Mutex, MutexGuard, PoisonError};

const STACK_SIZE: NonZeroU32 = NonZeroU32::new(12 * 1024).unwrap();
const BUDGET: NonZeroU32 = NonZeroU32::new(100).unwrap();

/// The interpreter keeps global state, so the tests that use it run one at a time.
fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn parse(text: &str) -> Vec<u8> {
    wat::parse_str(text).unwrap()
}

static WAIT: &[HostModule<u32>] = &[HostModule {
    name: c"host",
    functions: &[HostFunction::new(
        c"wait",
        &[Parameter::I32, Parameter::I64],
        true,
        wait,
    )],
}];

fn wait(mut caller: Caller<'_, u32>, arguments: Arguments<'_>) -> i32 {
    assert_eq!(arguments.i32(0), Some(7));
    assert_eq!(arguments.i64(1), Some(9));
    *caller.data_mut() += 1;
    caller.suspend();
    45
}

/// Records the extent of the memory at each call, then suspends.
static PAUSE: &[HostModule<Vec<usize>>] = &[HostModule {
    name: c"host",
    functions: &[HostFunction::new(c"pause", &[], false, pause)],
}];

fn pause(mut caller: Caller<'_, Vec<usize>>, _: Arguments<'_>) -> i32 {
    let (lengths, memory) = caller.data_and_memory().unwrap();
    lengths.push(memory.len());
    caller.suspend();
    0
}

#[test]
fn a_second_runtime_is_busy() {
    let _serial = serial();
    let _runtime = Runtime::<()>::new(&[]).unwrap();
    assert!(matches!(Runtime::<()>::new(&[]), Err(Error::Busy)));
}

#[test]
fn resume_continues_after_a_suspending_import_with_its_result() {
    let _serial = serial();
    let runtime = Runtime::new(WAIT).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "wait" (func $wait (param i32 i64) (result i32)))
            (memory 1 1)
            (func (export "_start")
                (i32.store (i32.const 16) (call $wait (i32.const 7) (i64.const 9))))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(0, STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_eq!(*instance.data(), 1);
    assert_eq!(&instance.data_and_memory().unwrap().1[16..20], &[0; 4]);
    assert_eq!(instance.resume(BUDGET).unwrap(), Call::Complete);
    assert_eq!(
        &instance.data_and_memory().unwrap().1[16..20],
        &45u32.to_le_bytes()
    );
}

#[test]
fn fixed_memory_keeps_its_address_and_stops_at_the_host_limit() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (memory 1 4)
            (func (export "_start")
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const 1)) (then unreachable))
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const -1)) (then unreachable)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 2).unwrap();
    let memory = instance.data_and_memory().unwrap().1;
    assert_eq!(memory.len(), 65_536);
    let address = memory.as_ptr();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Complete);
    let memory = instance.data_and_memory().unwrap().1;
    assert_eq!(memory.as_ptr(), address);
    assert_eq!(memory.len(), 2 * 65_536);
    assert_eq!(memory[65_536], 0);
}

#[test]
fn byte_page_memory_stops_at_the_host_limit() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (memory 3 19 (pagesize 1))
            (func (export "_start")
                (if (i32.ne (memory.grow (i32.const 5)) (i32.const 3)) (then unreachable)))
            (func (export "read_out_of_bounds") (drop (i32.load8_u (i32.const 8))))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 9).unwrap();
    let memory = instance.data_and_memory().unwrap().1;
    assert_eq!(memory.len(), 3);
    let address = memory.as_ptr();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Complete);
    let memory = instance.data_and_memory().unwrap().1;
    assert_eq!(memory, &[0; 8]);
    assert_eq!(memory.as_ptr(), address);
    assert!(matches!(
        instance.call(c"read_out_of_bounds", BUDGET),
        Err(Error::Trap(_))
    ));
}

#[test]
fn byte_page_memory_grows_between_suspensions_up_to_its_maximum() {
    let _serial = serial();
    let runtime = Runtime::new(PAUSE).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "pause" (func $pause))
            (memory 4 20 (pagesize 1))
            (func (export "_start")
                (if (i32.ne (memory.grow (i32.const 12)) (i32.const 4)) (then unreachable))
                (i32.store8 (i32.const 15) (i32.const 1))
                (call $pause)
                (if (i32.ne (memory.grow (i32.const 4)) (i32.const 16)) (then unreachable))
                (call $pause)
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const -1)) (then unreachable)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(vec![], STACK_SIZE, 0).unwrap();
    let address = instance.data_and_memory().unwrap().1.as_ptr();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_eq!(instance.resume(BUDGET).unwrap(), Call::Suspended);
    assert_eq!(instance.resume(BUDGET).unwrap(), Call::Complete);
    let (lengths, memory) = instance.data_and_memory().unwrap();
    assert_eq!(lengths, &[16, 20]);
    assert_eq!(memory.len(), 20);
    assert_eq!(memory[15], 1);
    assert_eq!(memory.as_ptr(), address);
}

#[test]
fn the_budget_suspends_a_loop_that_calls_no_import() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (memory 1 1)
            (func (export "_start") (local $count i32)
                (loop $again
                    (local.set $count (i32.add (local.get $count) (i32.const 1)))
                    (br_if $again (i32.lt_u (local.get $count) (i32.const 1000))))
                (i32.store (i32.const 0) (local.get $count)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

    let mut call = instance.call(c"_start", BUDGET).unwrap();
    let mut suspensions = 0;
    while call == Call::Suspended {
        suspensions += 1;
        assert!(suspensions < 1000);
        call = instance.resume(BUDGET).unwrap();
    }
    assert!(suspensions > 1);
    assert_eq!(
        &instance.data_and_memory().unwrap().1[..4],
        &1000u32.to_le_bytes()
    );
}

#[test]
fn a_guest_trap_is_an_error() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(r#"(module (func (export "_start") unreachable))"#))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

    assert!(matches!(
        instance.call(c"_start", BUDGET),
        Err(Error::Trap(message)) if message.contains("unreachable")
    ));
}

#[test]
fn a_caller_trap_ends_the_call_with_its_message() {
    static DENY: &[HostModule<()>] = &[HostModule {
        name: c"host",
        functions: &[HostFunction::new(c"deny", &[], false, deny)],
    }];

    fn deny(mut caller: Caller<'_, ()>, _: Arguments<'_>) -> i32 {
        caller.trap(c"denied by the host");
        0
    }

    let _serial = serial();
    let runtime = Runtime::new(DENY).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "deny" (func $deny))
            (memory 1 1)
            (func (export "_start")
                (call $deny)
                (i32.store (i32.const 0) (i32.const 1)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

    assert!(matches!(
        instance.call(c"_start", BUDGET),
        Err(Error::Trap(message)) if message.contains("denied by the host")
    ));
    assert_eq!(instance.data_and_memory().unwrap().1[0], 0);
}

#[test]
fn the_host_and_an_import_share_the_data_between_calls() {
    static ADD: &[HostModule<u32>] = &[HostModule {
        name: c"host",
        functions: &[HostFunction::new(c"add", &[], false, add)],
    }];

    fn add(mut caller: Caller<'_, u32>, _: Arguments<'_>) -> i32 {
        *caller.data_mut() += 1;
        0
    }

    let _serial = serial();
    let runtime = Runtime::new(ADD).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "add" (func $add))
            (func (export "_start") (call $add))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(10, STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Complete);
    *instance.data_mut() += 100;
    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Complete);
    assert_eq!(*instance.data(), 112);
}

#[test]
fn a_call_while_suspended_keeps_the_suspended_call() {
    let _serial = serial();
    let runtime = Runtime::new(PAUSE).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "pause" (func $pause))
            (memory 1 1)
            (func (export "_start")
                (call $pause)
                (i32.store8 (i32.const 0) (i32.const 1)))
            (func (export "other") (i32.store8 (i32.const 1) (i32.const 1)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(vec![], STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert!(matches!(
        instance.call(c"other", BUDGET),
        Err(Error::Suspended)
    ));
    assert_eq!(instance.resume(BUDGET).unwrap(), Call::Complete);
    assert_eq!(&instance.data_and_memory().unwrap().1[..2], &[1, 0]);
}

#[test]
fn resume_without_a_suspended_call_is_an_error() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(r#"(module (func (export "_start")))"#))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

    assert!(matches!(instance.resume(BUDGET), Err(Error::NotSuspended)));
    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Complete);
    assert!(matches!(instance.resume(BUDGET), Err(Error::NotSuspended)));
}

#[test]
fn a_missing_or_mistyped_export_is_an_invalid_command() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (func (export "parameter") (param i32))
            (func (export "result") (result i32) (i32.const 0))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

    for name in [c"missing", c"parameter", c"result"] {
        assert!(matches!(
            instance.call(name, BUDGET),
            Err(Error::InvalidCommand)
        ));
    }
}

#[test]
fn a_memory_without_a_maximum_needs_a_host_limit() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    for text in ["(module (memory 1))", "(module (memory 1 (pagesize 1)))"] {
        let module = runtime.load(parse(text)).unwrap();
        assert!(matches!(
            module.instantiate((), STACK_SIZE, 0),
            Err(Error::UnboundedMemory)
        ));
        assert!(module.instantiate((), STACK_SIZE, 2).is_ok());
    }
    for text in ["(module)", "(module (memory 1 2))"] {
        let module = runtime.load(parse(text)).unwrap();
        assert!(module.instantiate((), STACK_SIZE, 0).is_ok());
    }
}

#[test]
fn an_unknown_function_import_is_unlinked() {
    let _serial = serial();
    let runtime = Runtime::new(WAIT).unwrap();
    for text in [
        r#"(module (import "host" "missing" (func)))"#,
        r#"(module (import "other" "wait" (func (param i32 i64) (result i32))))"#,
        r#"(module (import "host" "wait" (func (param i32))))"#,
    ] {
        assert!(matches!(
            runtime.load(parse(text)),
            Err(Error::UnlinkedImport)
        ));
    }
}

#[test]
fn memory_table_and_global_imports_are_unsupported() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    for text in [
        r#"(module (import "host" "memory" (memory 1 1)))"#,
        r#"(module (import "host" "table" (table 1 funcref)))"#,
        r#"(module (import "host" "global" (global i32)))"#,
    ] {
        let result = runtime.load(parse(text)).map(|_| ());
        assert!(
            matches!(result, Err(Error::UnsupportedImport)),
            "{text}: {result:?}"
        );
    }
}
