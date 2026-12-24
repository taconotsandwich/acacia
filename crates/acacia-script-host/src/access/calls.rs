//! Script call types in declared access: a declared script names the call
//! types it uses, and each call type says what its calls reach.
//!
//! A call type such as `Physics3D` or `Rigidbody3D` reaches engine resources
//! that no `script` module exports, so a game cannot write their names in
//! `resource_read(..)`. The call type implements [`CallAccess`] instead,
//! listing what it reaches as [`LayoutClaim`]s in its own crate, where those
//! types are in scope. A declared script lists the call type in
//! `call_read(..)` or `call_write(..)`, and the `#[script]` derive folds the
//! claims into the record's access lists through [`AccessDeclaration`], so
//! registration, resolution, the scheduler and the violation gate see the
//! same lists as for names written out, and no engine type is exported.
//!
//! # The two forms
//!
//! `call_read(T)` grants `T::READ`, which holds claims on the read axes alone,
//! so a script that only reads through `T` stays as parallel as one that
//! names what it reads. `call_write(T)` grants `T::READ` and `T::WRITE`. A
//! declaration whose call types claim nothing, and that names nothing else,
//! fails the script's build: a record with every list empty is an exclusive
//! script's, which would reach everything.
//!
//! # How the lists merge
//!
//! A claimed name joins the list of its axis unless that list already holds
//! it. A claimed read is dropped when the paired write axis holds the name,
//! written out or claimed, since the write already covers it. What the script
//! writes out stays as written, so a written read of a name a call writes is
//! the same read-and-write contradiction resolution reports for written names.

use crate::registry::records::{
    AccessList, AccessName, CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_COUNT,
    CLAIM_AXIS_EVENT_READ, CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim,
};

/// What the calls of a script call type reach: the components, resources and
/// event streams, each as a [`LayoutClaim`] on the axis the calls reach it.
///
/// A claim's name is the one the host resolves the type by: an engine
/// component's [`Component::name`](acacia_ecs::Component::name), or a
/// resource's or event's [`resource_name`](super::resource_name) or
/// [`event_name`](super::event_name). [`layout_claim`] records the type's
/// layout beside it, in the call type's compilation graph.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a script call type",
    label = "named in `call_read(..)` or `call_write(..)`",
    note = "a script call type implements `CallAccess` to say what its calls reach"
)]
pub trait CallAccess {
    /// What the calls that take `&ScriptCtx` reach, on the read axes alone:
    /// what `call_read(Self)` grants.
    const READ: &'static [LayoutClaim];
    /// What the calls that take `&mut ScriptCtx` reach beyond
    /// [`READ`](Self::READ). `call_write(Self)` grants both.
    const WRITE: &'static [LayoutClaim];
}

/// Build one [`LayoutClaim`] for the name `name` on `axis` (one of the
/// `CLAIM_AXIS_*` constants), recording `T`'s size and alignment **in the
/// calling compilation graph**: the derive expands it in the plugin, and a
/// call type's crate evaluates it in the image that calls it, so the claim
/// carries that image's layout for the host to verify against its own.
pub const fn layout_claim<T>(name: &'static str, axis: usize) -> LayoutClaim {
    LayoutClaim {
        name,
        axis,
        size: core::mem::size_of::<T>(),
        align: core::mem::align_of::<T>(),
    }
}

/// One script's `#[script(access(..))]` as written: the lists it names, the
/// layout claims of those names, and the claims of the call types it uses.
///
/// [`list`](Self::list) and [`claims`](Self::claims) give the record's access
/// lists and layout claims with the call types folded in, as the module docs
/// say. They are `const`, so the derive sizes the record's `static` arrays
/// with [`list_len`](Self::list_len) and [`claims_len`](Self::claims_len), and
/// a malformed call type fails the script's build.
#[derive(Clone, Copy, Debug)]
pub struct AccessDeclaration {
    /// The names written on each axis, indexed by the `CLAIM_AXIS_*` value.
    pub lists: [AccessList; CLAIM_AXIS_COUNT],
    /// The layout claims of the written names.
    pub claims: &'static [LayoutClaim],
    /// [`CallAccess::READ`] of every call type in `call_read(..)` or
    /// `call_write(..)`.
    pub reads: &'static [&'static [LayoutClaim]],
    /// [`CallAccess::WRITE`] of every call type in `call_write(..)`.
    pub writes: &'static [&'static [LayoutClaim]],
}

impl AccessDeclaration {
    /// The length of the record's list on `axis`.
    ///
    /// # Panics
    ///
    /// As [`claims_len`](Self::claims_len) does.
    pub const fn list_len(&self, axis: usize) -> usize {
        self.check_calls();
        let mut len = self.lists[axis].len();
        let mut call = 0;
        while call < self.call_count() {
            if self.call(call).axis == axis && self.adds(call) {
                len += 1;
            }
            call += 1;
        }
        len
    }

    /// The record's list on `axis`: the written names, then each claimed name
    /// the merge adds, in the order the call types were declared.
    ///
    /// # Panics
    ///
    /// When `N` is not [`list_len`](Self::list_len) of `axis`.
    pub const fn list<const N: usize>(&self, axis: usize) -> [AccessName; N] {
        let mut out: [AccessName; N] = [""; N];
        let written = self.lists[axis];
        let mut at = 0;
        while at < written.len() {
            out[at] = written[at];
            at += 1;
        }
        let mut call = 0;
        while call < self.call_count() {
            let claim = self.call(call);
            if claim.axis == axis && self.adds(call) {
                out[at] = claim.name;
                at += 1;
            }
            call += 1;
        }
        assert!(at == N, "an access list's length is its `list_len`");
        out
    }

    /// The number of the record's layout claims.
    ///
    /// # Panics
    ///
    /// When a call type claims an axis that is not a `CLAIM_AXIS_*` value, or
    /// its [`CallAccess::READ`] claims a write axis, or when the declaration
    /// names call types and every list it folds to is empty.
    pub const fn claims_len(&self) -> usize {
        self.check_calls();
        let mut len = self.claims.len();
        let mut call = 0;
        while call < self.call_count() {
            if self.adds(call) {
                len += 1;
            }
            call += 1;
        }
        len
    }

    /// The record's layout claims: those of the written names, then each claim
    /// the merge adds.
    ///
    /// # Panics
    ///
    /// When `N` is not [`claims_len`](Self::claims_len).
    pub const fn claims<const N: usize>(&self) -> [LayoutClaim; N] {
        let blank = LayoutClaim {
            name: "",
            axis: 0,
            size: 0,
            align: 0,
        };
        let mut out = [blank; N];
        let mut at = 0;
        while at < self.claims.len() {
            out[at] = self.claims[at];
            at += 1;
        }
        let mut call = 0;
        while call < self.call_count() {
            if self.adds(call) {
                out[at] = self.call(call);
                at += 1;
            }
            call += 1;
        }
        assert!(at == N, "the claim list's length is its `claims_len`");
        out
    }

    /// Refuse a call claim on an unknown axis, a write among the reads, and
    /// call types that leave every list empty, since a record with no access
    /// is an exclusive script's.
    const fn check_calls(&self) {
        let mut written = 0;
        let mut axis = 0;
        while axis < CLAIM_AXIS_COUNT {
            written += self.lists[axis].len();
            axis += 1;
        }
        assert!(
            self.reads.is_empty() || written + self.call_count() > 0,
            "the declared call types reach nothing, which would leave the script exclusive: \
             declare what else it reaches"
        );
        let mut call = 0;
        while call < self.call_count() {
            let axis = self.call(call).axis;
            assert!(axis < CLAIM_AXIS_COUNT, "a call type claims an unknown access axis");
            assert!(
                call >= self.read_count() || is_read_axis(axis),
                "a call type's `READ` claims a write: `call_read(..)` grants reads alone"
            );
            call += 1;
        }
    }

    /// Whether call claim `call` adds its name to its axis: no list holds the
    /// name on that axis yet, and no write covers a read.
    const fn adds(&self, call: usize) -> bool {
        let claim = self.call(call);
        if holds(self.lists[claim.axis], claim.name) || self.claimed(claim.axis, claim.name, call) {
            return false;
        }
        match write_axis_of(claim.axis) {
            Some(write) => !holds(self.lists[write], claim.name) && !self.claimed(write, claim.name, self.call_count()),
            None => true,
        }
    }

    /// Whether a call claim before `end` names `name` on `axis`.
    const fn claimed(&self, axis: usize, name: &str, end: usize) -> bool {
        let mut call = 0;
        while call < end {
            let claim = self.call(call);
            if claim.axis == axis && same(claim.name, name) {
                return true;
            }
            call += 1;
        }
        false
    }

    /// The number of call claims: every claim of [`reads`](Self::reads), then
    /// every claim of [`writes`](Self::writes).
    const fn call_count(&self) -> usize {
        self.read_count() + total(self.writes)
    }

    /// The number of claims in [`reads`](Self::reads).
    const fn read_count(&self) -> usize {
        total(self.reads)
    }

    /// Call claim `call`, counting through [`reads`](Self::reads) and then
    /// [`writes`](Self::writes).
    const fn call(&self, call: usize) -> LayoutClaim {
        let reads = self.read_count();
        if call < reads {
            nth(self.reads, call)
        } else {
            nth(self.writes, call - reads)
        }
    }
}

/// The write axis a read axis pairs with, `None` for the axes that have no
/// pair: the write axes themselves and the event reads.
const fn write_axis_of(axis: usize) -> Option<usize> {
    match axis {
        CLAIM_AXIS_COMPONENT_READ => Some(CLAIM_AXIS_COMPONENT_WRITE),
        CLAIM_AXIS_RESOURCE_READ => Some(CLAIM_AXIS_RESOURCE_WRITE),
        _ => None,
    }
}

/// Whether `axis` is one of the read axes: component, resource or event reads.
const fn is_read_axis(axis: usize) -> bool {
    write_axis_of(axis).is_some() || axis == CLAIM_AXIS_EVENT_READ
}

/// The number of claims in every slice of `lists`.
const fn total(lists: &[&[LayoutClaim]]) -> usize {
    let mut count = 0;
    let mut list = 0;
    while list < lists.len() {
        count += lists[list].len();
        list += 1;
    }
    count
}

/// Claim `index` of the slices of `lists`, counted one slice after another.
const fn nth(lists: &[&[LayoutClaim]], index: usize) -> LayoutClaim {
    let mut rest = index;
    let mut list = 0;
    while rest >= lists[list].len() {
        rest -= lists[list].len();
        list += 1;
    }
    lists[list][rest]
}

/// Whether `names` holds `name`.
const fn holds(names: &[AccessName], name: &str) -> bool {
    let mut at = 0;
    while at < names.len() {
        if same(names[at], name) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether two names are the same bytes.
const fn same(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut at = 0;
    while at < left.len() {
        if left[at] != right[at] {
            return false;
        }
        at += 1;
    }
    true
}
