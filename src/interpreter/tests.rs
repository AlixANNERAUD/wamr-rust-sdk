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
    functions: &[HostFunction::new(c"wait", c"(iI)i", wait)],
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
    functions: &[HostFunction::new(c"pause", c"()", pause)],
}];

fn pause(mut caller: Caller<'_, Vec<usize>>, _: Arguments<'_>) -> i32 {
    let (lengths, memory) = caller.data_and_memory().unwrap();
    lengths.push(memory.len());
    caller.suspend();
    0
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
fn resume_with_result_replaces_the_result_of_the_suspending_import() {
    let _serial = serial();
    let runtime = Runtime::new(WAIT).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "wait" (func $wait (param i32 i64) (result i32)))
            (memory 1 1)
            (func $tail (result i32) (return_call $wait (i32.const 7) (i64.const 9)))
            (func (export "_start")
                (i32.store (i32.const 16)
                    (i32.add (i32.const 1000) (call $wait (i32.const 7) (i64.const 9))))
                (i32.store (i32.const 20) (call $tail)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(0, STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    let call = instance.resume_with_result(-3, BUDGET).unwrap();
    assert_eq!(call, Call::Suspended);
    assert_eq!(*instance.data(), 2);
    // The import `wait` suspended the call again, through a tail call.
    let call = instance.resume_with_result(123, BUDGET).unwrap();
    assert_eq!(call, Call::Complete);
    let memory = instance.data_and_memory().unwrap().1;
    assert_eq!(&memory[16..20], &997i32.to_le_bytes());
    assert_eq!(&memory[20..24], &123i32.to_le_bytes());
}

#[test]
fn resume_with_result_without_a_suspended_call_is_an_error() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(r#"(module (func (export "_start")))"#))
        .unwrap();
    let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

    let result = instance.resume_with_result(1, BUDGET);
    assert!(matches!(result, Err(Error::NotSuspended)));
}

/// Checks that `resume_with_result` refuses the suspended call and keeps it:
/// the guest stores 5 at address 0, then completes, and nothing changes it.
fn assert_no_import_result(instance: &mut Instance<'_, '_, impl Sized>) {
    assert!(matches!(
        instance.resume_with_result(-1, BUDGET),
        Err(Error::NoImportResult)
    ));
    assert_eq!(instance.resume(NonZeroU32::MAX).unwrap(), Call::Complete);
    assert_eq!(
        instance.data_and_memory().unwrap().1[..4],
        5i32.to_le_bytes()
    );
}

#[test]
fn resume_with_result_after_a_budget_suspension_is_refused() {
    let _serial = serial();
    let runtime = Runtime::new(WAIT).unwrap();
    // The budget stops the loop with values of the guest on the operand stack.
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "wait" (func $wait (param i32 i64) (result i32)))
            (memory 1 1)
            (func (export "_start") (local $count i32)
                (i32.const 5)
                (loop $again
                    (local.set $count (i32.add (local.get $count) (i32.const 1)))
                    (br_if $again (i32.lt_u (local.get $count) (i32.const 1000))))
                (local.set $count)
                (i32.store (i32.const 0) (local.get $count)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(0, STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_no_import_result(&mut instance);
}

#[test]
fn resume_with_result_after_an_import_that_returned_before_the_budget_is_refused() {
    let _serial = serial();
    // `step` asks for a suspension. The call after it does not, and the budget
    // stops the guest later. Only the first suspension has an import result.
    static RETURN: &[HostModule<u32>] = &[HostModule {
        name: c"host",
        functions: &[
            HostFunction::new(c"wait", c"(iI)i", wait),
            HostFunction::new(c"value", c"()i", value),
        ],
    }];

    fn value(_: Caller<'_, u32>, _: Arguments<'_>) -> i32 {
        5
    }

    let runtime = Runtime::new(RETURN).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "wait" (func $wait (param i32 i64) (result i32)))
            (import "host" "value" (func $value (result i32)))
            (memory 1 1)
            (func (export "_start") (local $count i32)
                (drop (call $wait (i32.const 7) (i64.const 9)))
                (call $value)
                (loop $again
                    (local.set $count (i32.add (local.get $count) (i32.const 1)))
                    (br_if $again (i32.lt_u (local.get $count) (i32.const 1000))))
                (local.set $count)
                (i32.store (i32.const 0) (local.get $count)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(0, STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_eq!(instance.resume(BUDGET).unwrap(), Call::Suspended);
    assert_no_import_result(&mut instance);
}

#[test]
fn resume_with_result_after_an_import_without_a_result_is_refused() {
    let _serial = serial();
    static PAUSE_ONLY: &[HostModule<u32>] = &[HostModule {
        name: c"host",
        functions: &[HostFunction::new(c"pause", c"()", pause_only)],
    }];

    fn pause_only(mut caller: Caller<'_, u32>, _: Arguments<'_>) -> i32 {
        caller.suspend();
        0
    }

    let runtime = Runtime::new(PAUSE_ONLY).unwrap();
    // The value 5 is on the operand stack when the import suspends.
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "pause" (func $pause))
            (memory 1 1)
            (func (export "_start") (local $value i32)
                (i32.const 5)
                (call $pause)
                (local.set $value)
                (i32.store (i32.const 0) (local.get $value)))
        )"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(0, STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_no_import_result(&mut instance);
}

// The host functions declare no `i64` result, so a module that expects one
// does not load, and no call can suspend in such an import.
#[test]
fn an_import_with_an_i64_result_is_unlinked() {
    let _serial = serial();
    let runtime = Runtime::new(WAIT).unwrap();
    let result = runtime
        .load(parse(
            r#"(module (import "host" "wait" (func (param i32 i64) (result i64))))"#,
        ))
        .map(|_| ());
    assert!(matches!(result, Err(Error::UnlinkedImport)), "{result:?}");
}

// A tail call from the command to an import that suspends leaves no
// instruction to stop at: the call completes, and no result is pending.
#[test]
fn a_tail_call_from_the_command_to_a_suspending_import_completes() {
    let _serial = serial();
    static WAIT_VOID: &[HostModule<u32>] = &[HostModule {
        name: c"host",
        functions: &[HostFunction::new(c"pause", c"()", pause_only)],
    }];

    fn pause_only(mut caller: Caller<'_, u32>, _: Arguments<'_>) -> i32 {
        *caller.data_mut() += 1;
        caller.suspend();
        0
    }

    let runtime = Runtime::new(WAIT_VOID).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (import "host" "pause" (func $pause))
            (func (export "_start") (return_call $pause)))"#,
        ))
        .unwrap();
    let mut instance = module.instantiate(0, STACK_SIZE, 0).unwrap();

    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Complete);
    assert_eq!(*instance.data(), 1);
    assert!(matches!(
        instance.resume_with_result(1, BUDGET),
        Err(Error::NotSuspended)
    ));
}

#[test]
fn a_signature_built_in_a_constant_matches_the_literal() {
    const BUILT: [u8; 6] = signature(&[Parameter::I32, Parameter::I64], true);
    assert_eq!(signature_text(&BUILT), c"(iI)i");
    const EMPTY: [u8; 4] = signature(&[], false);
    assert_eq!(signature_text(&EMPTY), c"()");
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
        functions: &[HostFunction::new(c"deny", c"()", deny)],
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
        functions: &[HostFunction::new(c"add", c"()", add)],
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
fn a_host_maximum_below_the_initial_memory_is_refused() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    for (text, below, enough) in [
        ("(module (memory 3 4))", 2, 3),
        (
            "(module (memory 3 4) (func (drop (memory.grow (i32.const 1)))))",
            2,
            3,
        ),
        ("(module (memory 300 400 (pagesize 1)))", 299, 300),
    ] {
        let module = runtime.load(parse(text)).unwrap();
        assert!(matches!(
            module.instantiate((), STACK_SIZE, below),
            Err(Error::MaximumBelowInitialMemory)
        ));
        assert!(module.instantiate((), STACK_SIZE, enough).is_ok(), "{text}");
    }
}

// The checks of the host maximum use 32-bit page counts and have no memory64
// branch. This is correct only while the profile builds without memory64: a
// memory64 module must never reach the instantiation checks.
#[test]
fn a_memory64_module_is_refused_at_load() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    for text in [
        "(module (memory i64 1 2))",
        "(module (memory i64 3 4 (pagesize 1)))",
        "(module (memory i64 1))",
    ] {
        assert!(
            matches!(runtime.load(parse(text)), Err(Error::Load(_))),
            "{text}"
        );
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

/// The host data of one guest in the tests that interleave guests.
struct Guest {
    offset: i32,
    steps: Vec<i32>,
}

impl Guest {
    fn new(offset: i32) -> Self {
        Self {
            offset,
            steps: vec![],
        }
    }
}

static STEP: &[HostModule<Guest>] = &[HostModule {
    name: c"host",
    functions: &[HostFunction::new(c"step", c"(i)i", step)],
}];

fn step(mut caller: Caller<'_, Guest>, arguments: Arguments<'_>) -> i32 {
    let argument = arguments.i32(0).unwrap();
    caller.data_mut().steps.push(argument);
    caller.suspend();
    caller.data().offset + argument
}

/// Suspends three times, once below a second WebAssembly frame, and keeps
/// values in locals across the suspensions.
const STEPS: &str = r#"(module
    (import "host" "step" (func $step (param i32) (result i32)))
    (memory 1 1)
    (func $nested (param $base i32) (result i32) (local $kept i32)
        (local.set $kept (i32.add (local.get $base) (i32.const 1000)))
        (i32.add (local.get $kept) (call $step (i32.const 2))))
    (func (export "_start") (local $first i32)
        (local.set $first (call $step (i32.const 1)))
        (i32.store (i32.const 0) (call $nested (local.get $first)))
        (i32.store (i32.const 4) (call $step (i32.const 3))))
)"#;

fn word(instance: &mut Instance<'_, '_, Guest>, index: usize) -> u32 {
    let memory = instance.data_and_memory().unwrap().1;
    u32::from_le_bytes(memory[4 * index..][..4].try_into().unwrap())
}

#[test]
fn two_suspended_instances_resume_in_turn() {
    let _serial = serial();
    // Two runtimes register the same imports.
    let runtime_a = Runtime::new(STEP).unwrap();
    let runtime_b = Runtime::new(STEP).unwrap();
    let module_a = runtime_a.load(parse(STEPS)).unwrap();
    let module_b = runtime_b.load(parse(STEPS)).unwrap();
    let mut a = module_a
        .instantiate(Guest::new(100), STACK_SIZE, 0)
        .unwrap();
    let mut b = module_b
        .instantiate(Guest::new(200), STACK_SIZE, 0)
        .unwrap();

    assert_eq!(a.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_eq!(b.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_eq!(a.data().steps, [1]);
    assert_eq!(b.data().steps, [1]);

    assert_eq!(a.resume(BUDGET).unwrap(), Call::Suspended);
    assert_eq!(b.resume(BUDGET).unwrap(), Call::Suspended);
    assert_eq!(a.data().steps, [1, 2]);
    assert_eq!(b.data().steps, [1, 2]);
    assert_eq!((word(&mut a, 0), word(&mut b, 0)), (0, 0));

    assert_eq!(a.resume(BUDGET).unwrap(), Call::Suspended);
    assert_eq!((word(&mut a, 0), word(&mut b, 0)), (101 + 1000 + 102, 0));
    assert_eq!(b.resume(BUDGET).unwrap(), Call::Suspended);
    assert_eq!(word(&mut b, 0), 201 + 1000 + 202);
    assert_eq!(a.data().steps, [1, 2, 3]);
    assert_eq!(b.data().steps, [1, 2, 3]);

    assert_eq!(a.resume(BUDGET).unwrap(), Call::Complete);
    assert_eq!((word(&mut a, 1), word(&mut b, 1)), (103, 0));
    assert_eq!(b.resume(BUDGET).unwrap(), Call::Complete);
    assert_eq!(word(&mut b, 1), 203);
}

#[test]
fn instances_of_one_module_have_their_own_budget_and_memory() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let module = runtime
        .load(parse(
            r#"(module
            (memory 1 1)
            (func (export "_start") (local $count i32)
                (loop $again
                    (local.set $count (i32.add (local.get $count) (i32.const 1)))
                    (i32.store (i32.const 0) (local.get $count))
                    (br_if $again (i32.lt_u (local.get $count) (i32.const 100)))))
        )"#,
        ))
        .unwrap();
    let mut slow = module.instantiate((), STACK_SIZE, 0).unwrap();
    let mut fast = module.instantiate((), STACK_SIZE, 0).unwrap();
    let small = NonZeroU32::new(50).unwrap();
    let large = NonZeroU32::new(10_000).unwrap();

    assert_eq!(slow.call(c"_start", small).unwrap(), Call::Suspended);
    assert_eq!(fast.call(c"_start", large).unwrap(), Call::Complete);
    assert_eq!(fast.data_and_memory().unwrap().1[0], 100);
    let reached = slow.data_and_memory().unwrap().1[0];
    assert!(reached > 0 && reached < 100);
    assert_eq!(slow.resume(large).unwrap(), Call::Complete);
    assert_eq!(slow.data_and_memory().unwrap().1[0], 100);
}

#[test]
fn runtimes_with_the_same_import_names_link_their_own_functions() {
    // The same module and name as `STEP`, with another data type.
    static OTHER: &[HostModule<Vec<u64>>] = &[HostModule {
        name: c"host",
        functions: &[HostFunction::new(c"step", c"(i)i", other)],
    }];

    fn other(mut caller: Caller<'_, Vec<u64>>, arguments: Arguments<'_>) -> i32 {
        caller.data_mut().push(arguments.i32(0).unwrap() as u64);
        0
    }

    let _serial = serial();
    let first = Runtime::new(STEP).unwrap();
    let second = Runtime::new(OTHER).unwrap();
    let source = r#"(module
        (import "host" "step" (func $step (param i32) (result i32)))
        (func (export "_start") (drop (call $step (i32.const 5))))
    )"#;
    // Load in the opposite order of creation, then once more in turn.
    let second_module = second.load(parse(source)).unwrap();
    let first_module = first.load(parse(source)).unwrap();
    let again = second.load(parse(source)).unwrap();

    let mut a = first_module
        .instantiate(Guest::new(0), STACK_SIZE, 0)
        .unwrap();
    let mut b = second_module.instantiate(vec![], STACK_SIZE, 0).unwrap();
    let mut c = again.instantiate(vec![1], STACK_SIZE, 0).unwrap();
    assert_eq!(a.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    assert_eq!(b.call(c"_start", BUDGET).unwrap(), Call::Complete);
    assert_eq!(c.call(c"_start", BUDGET).unwrap(), Call::Complete);
    assert_eq!(a.data().steps, [5]);
    assert_eq!(b.data(), &[5]);
    assert_eq!(c.data(), &[1, 5]);
}

#[test]
fn a_suspended_instance_survives_the_drop_of_another_runtime() {
    let _serial = serial();
    let first = Runtime::new(STEP).unwrap();
    let second = Runtime::new(STEP).unwrap();
    let module = second.load(parse(STEPS)).unwrap();
    let mut instance = module.instantiate(Guest::new(0), STACK_SIZE, 0).unwrap();
    assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);

    drop(first);
    while instance.resume(BUDGET).unwrap() == Call::Suspended {}
    assert_eq!(word(&mut instance, 1), 3);
}

#[test]
fn threads_can_create_and_use_runtimes_at_the_same_time() {
    let _serial = serial();
    let threads: Vec<_> = (0..4)
        .map(|thread| {
            std::thread::spawn(move || {
                for _ in 0..50 {
                    let runtime = Runtime::new(STEP).unwrap();
                    let module = runtime.load(parse(STEPS)).unwrap();
                    let mut instance = module
                        .instantiate(Guest::new(thread), STACK_SIZE, 0)
                        .unwrap();
                    let mut call = instance.call(c"_start", BUDGET).unwrap();
                    while call == Call::Suspended {
                        call = instance.resume(BUDGET).unwrap();
                    }
                    assert_eq!(word(&mut instance, 1), thread as u32 + 3);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn the_native_stack_boundary_of_an_instance_applies_to_calls_and_resumes() {
    // Every stack is below this address, so any check fails.
    let above_every_stack = usize::MAX as *const u8;
    let _serial = serial();
    let runtime = Runtime::new(STEP).unwrap();
    let module = runtime.load(parse(STEPS)).unwrap();
    let new_instance = || module.instantiate(Guest::new(0), STACK_SIZE, 0).unwrap();
    let overflow = |result| matches!(result, Err(Error::Trap(message)) if message.contains("native stack overflow"));

    let mut called = new_instance();
    let mut resumed = new_instance();
    let mut restored = new_instance();
    assert_eq!(resumed.call(c"_start", BUDGET).unwrap(), Call::Suspended);
    // SAFETY: A boundary that is too high cannot hide an overflow.
    unsafe {
        called.set_native_stack_boundary(above_every_stack);
        resumed.set_native_stack_boundary(above_every_stack);
        restored.set_native_stack_boundary(above_every_stack);
        restored.set_native_stack_boundary(core::ptr::null());
    }
    assert!(overflow(called.call(c"_start", BUDGET)));
    assert!(overflow(resumed.resume(BUDGET)));
    assert_eq!(restored.call(c"_start", BUDGET).unwrap(), Call::Suspended);
}

// A native signature matches only the first result. The SDK refuses a module
// with an import that has more than one result at load. Current WAMR also traps at the call, and older WAMR drops the
// results of an import that has three result cells or more.
#[test]
fn an_import_with_several_results_is_unlinked() {
    let _serial = serial();
    let runtime = Runtime::new(WAIT).unwrap();
    for results in ["i32 i32", "i32 i32 i32"] {
        let text = alloc::format!(
            r#"(module (import "host" "wait" (func (param i32 i64) (result {results}))))"#
        );
        let result = runtime.load(parse(&text)).map(|_| ());
        assert!(
            matches!(result, Err(Error::UnlinkedImport)),
            "{results}: {result:?}"
        );
    }
}

#[cfg(feature = "host-output")]
mod host_output {
    use super::*;
    use core::ffi::c_char;

    static OUTPUT: Mutex<std::string::String> = Mutex::new(std::string::String::new());

    /// The host function that the C function `wamr_sdk_vprintf` calls with the
    /// formatted text.
    #[no_mangle]
    extern "C" fn wamr_sdk_write(text: *const c_char, length: usize) {
        // SAFETY: The C function passes a pointer to `length` readable bytes.
        let bytes = unsafe { core::slice::from_raw_parts(text.cast::<u8>(), length) };
        OUTPUT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_str(&std::string::String::from_utf8_lossy(bytes));
    }

    #[cfg(all(feature = "dump-call-stack", feature = "name-section"))]
    #[test]
    fn a_trap_dumps_the_call_stack_with_function_names() {
        let _serial = serial();
        OUTPUT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        let runtime = Runtime::<()>::new(&[]).unwrap();
        let module = runtime
            .load(parse(
                r#"(module
                (func $inner unreachable)
                (func $outer (call $inner))
                (func (export "_start") (call $outer)))"#,
            ))
            .unwrap();
        let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

        assert!(matches!(
            instance.call(c"_start", BUDGET),
            Err(Error::Trap(_))
        ));
        let output = OUTPUT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert!(output.contains("- inner"), "{output}");
        assert!(output.contains("- outer"), "{output}");
    }

    #[cfg(feature = "dump-call-stack")]
    #[test]
    fn a_suspension_does_not_dump_the_call_stack() {
        let _serial = serial();
        OUTPUT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        let runtime = Runtime::<()>::new(&[]).unwrap();
        let module = runtime
            .load(parse(
                r#"(module
                (func (export "_start") (local $count i32)
                    (loop $again
                        (local.set $count (i32.add (local.get $count) (i32.const 1)))
                        (br_if $again (i32.lt_u (local.get $count) (i32.const 1000))))))"#,
            ))
            .unwrap();
        let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();

        assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Suspended);
        assert_eq!(instance.resume(BUDGET).unwrap(), Call::Suspended);

        let output = OUTPUT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert!(output.is_empty(), "{output}");
    }
}

#[test]
#[cfg(feature = "read_only_binary")]
fn borrow_one_binary_for_two_instances() {
    let _serial = serial();
    let runtime = Runtime::<()>::new(&[]).unwrap();
    let mut bytes = parse(
        r#"(module (memory 1 1) (data (i32.const 0) "abc")
        (func (export "_start") (drop (i64.const 1))))"#,
    );
    let original = bytes.clone();
    assert!(runtime.load_read_only(&bytes).is_err());
    runtime.prepare_binary(&mut bytes).unwrap();
    assert_eq!(bytes.len(), original.len());
    assert_ne!(bytes, original);
    assert!(runtime.load(bytes.clone()).is_err());
    let prepared = bytes.clone();
    let first = runtime.load_read_only(&bytes).unwrap();
    let second = runtime.load_read_only(&bytes).unwrap();
    for module in [&first, &second] {
        let mut instance = module.instantiate((), STACK_SIZE, 0).unwrap();
        assert_eq!(instance.call(c"_start", BUDGET).unwrap(), Call::Complete);
        assert_eq!(&instance.data_and_memory().unwrap().1[..3], b"abc");
    }
    drop((first, second));
    assert_eq!(bytes, prepared);
    runtime.load(original).unwrap();
}
