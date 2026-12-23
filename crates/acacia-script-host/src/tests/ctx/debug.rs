//! `Debug` lines reach the installed seam with their level, category, caller
//! and node.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;
use std::thread_local;

use acacia_ecs::{Entity, World, WorldAccess};

use super::{Debug, DebugSeam};
use crate::ctx::{ScriptCtx, ScriptSeams};

#[derive(Debug, PartialEq)]
struct Line {
    level: u8,
    message: String,
    category: String,
    file: String,
    line: u32,
    node: Entity,
}

thread_local! {
    static LINES: RefCell<Vec<Line>> = const { RefCell::new(Vec::new()) };
}

/// A seam standing in for the host's log path, recording every line.
fn recording_seam() -> DebugSeam {
    DebugSeam {
        log: |level, message, category, file, line, node| {
            LINES.with(|lines| {
                lines.borrow_mut().push(Line {
                    level,
                    message: message.to_string(),
                    category: category.to_string(),
                    file: file.to_string(),
                    line,
                    node,
                })
            })
        },
    }
}

fn drain() -> Vec<Line> {
    LINES.with(|lines| lines.borrow_mut().drain(..).collect())
}

#[test]
fn each_member_writes_its_level_and_category_from_the_calling_line() {
    let mut world = World::new();
    let node = world.spawn();
    let seams = ScriptSeams::default().with_debug(recording_seam());
    let ctx = ScriptCtx::new(node, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    let _ = drain();

    let first = line!() + 1;
    Debug::log(&ctx, "hello");
    Debug::log_warning(&ctx, "careful");
    Debug::log_error(&ctx, "broken");
    Debug::assert(&ctx, true, "holds");
    Debug::assert(&ctx, false, "fails");

    let line = |level: u8, message: &str, category: &str, line: u32| Line {
        level,
        message: message.to_string(),
        category: category.to_string(),
        file: file!().to_string(),
        line,
        node,
    };
    let mut expected = Vec::new();
    if cfg!(debug_assertions) {
        expected.push(line(0, "hello", "General", first));
        expected.push(line(1, "careful", "General", first + 1));
    }
    expected.push(line(2, "broken", "General", first + 2));
    expected.push(line(4, "fails", "Assert", first + 4));
    assert_eq!(drain(), expected);
}

#[test]
fn an_unavailable_seam_writes_nothing_and_does_not_fail() {
    let mut world = World::new();
    let node = world.spawn();
    let seams = ScriptSeams::default().with_debug(DebugSeam::unavailable());
    let ctx = ScriptCtx::new(node, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    let _ = drain();

    Debug::log_error(&ctx, "nowhere");

    assert!(drain().is_empty());
}
