//! Grid track sizing. Tracks live in one bounded flat list; composite kinds
//! reference their children by index into that same list instead of nesting.

use crate::abi::{AbiDecodeError, AbiPayload4, abi_is_zeroed};

use super::units::UILengthPercentage;

crate::abi_union! {
    /// How many times a `Repeat` track repeats its child range.
    pub struct UITrackRepeat {
        /// Which repetition rule a [`UITrackRepeat`] carries.
        kind: UITrackRepeatKind,
        /// Decoded repetition rule.
        data: UITrackRepeatData,
        payload: AbiPayload4<4>,
        variants {
            /// An explicit, nonzero repetition count.
            Count = 0 (count: u32),
            /// Repeat to fill the container, keeping empty repetitions.
            AutoFill = 1,
            /// Repeat to fill the container, collapsing empty repetitions.
            AutoFit = 2,
        }
    }
}

impl UITrackRepeat {
    /// The canonical zero repetition, used by every non-`Repeat` track.
    pub fn zeroed() -> Self {
        Self::new(UITrackRepeatData::Count(0))
    }

    /// An explicit repetition count.
    pub fn count(count: u32) -> Self {
        Self::new(UITrackRepeatData::Count(count))
    }
}

crate::abi_enum! {
    /// How one grid track is sized.
    pub enum UITrackKind {
        /// Sized by its content, growing to fill free space.
        Auto = 0,
        /// Sized to the minimum content contribution.
        MinContent = 1,
        /// Sized to the maximum content contribution.
        MaxContent = 2,
        /// Sized by an explicit length or percentage.
        Length = 3,
        /// Sized by a fraction of the free space.
        Fraction = 4,
        /// Sized between two child tracks.
        MinMax = 5,
        /// Sized by content, clamped by an explicit length or percentage.
        FitContent = 6,
        /// A repetition of a child track range.
        Repeat = 7,
    }
}

crate::abi_record! {
    /// One entry of the flat track list.
    ///
    /// `first_child` and `child_count` address the same flat list the track
    /// itself lives in: `MinMax` names exactly two children and `Repeat` names
    /// the range it repeats. Fields the active kind does not use are zero.
    pub struct UITrack {
        /// How the track is sized.
        pub kind: UITrackKind,
        /// Explicit size, for `Length` and `FitContent`.
        pub value: UILengthPercentage,
        /// Free-space fraction, for `Fraction`.
        pub scalar: f32,
        /// Index of the first child track, for `MinMax` and `Repeat`.
        pub first_child: u32,
        /// Number of child tracks, for `MinMax` and `Repeat`.
        pub child_count: u32,
        /// Repetition rule, for `Repeat`.
        pub repeat: UITrackRepeat,
    }
    validate(this) {
        let uses_value = matches!(this.kind, UITrackKind::Length | UITrackKind::FitContent);
        let uses_scalar = matches!(this.kind, UITrackKind::Fraction);
        let uses_children = matches!(this.kind, UITrackKind::MinMax | UITrackKind::Repeat);
        let uses_repeat = matches!(this.kind, UITrackKind::Repeat);

        if !uses_value && !abi_is_zeroed(&this.value) {
            return Err(AbiDecodeError::ReservedNotZero {
                record: "UITrack",
                field: "value",
            });
        }
        if !uses_scalar && this.scalar != 0.0 {
            return Err(AbiDecodeError::ReservedNotZero {
                record: "UITrack",
                field: "scalar",
            });
        }
        if !uses_children && (this.first_child != 0 || this.child_count != 0) {
            return Err(AbiDecodeError::ReservedNotZero {
                record: "UITrack",
                field: "first_child",
            });
        }
        if !uses_repeat && !abi_is_zeroed(&this.repeat) {
            return Err(AbiDecodeError::ReservedNotZero {
                record: "UITrack",
                field: "repeat",
            });
        }
        if matches!(this.kind, UITrackKind::MinMax) && this.child_count != 2 {
            return Err(AbiDecodeError::OutOfRange {
                record: "UITrack",
                field: "child_count",
            });
        }
        if uses_repeat {
            if this.child_count == 0 {
                return Err(AbiDecodeError::OutOfRange {
                    record: "UITrack",
                    field: "child_count",
                });
            }
            if this.repeat.data()? == UITrackRepeatData::Count(0) {
                return Err(AbiDecodeError::OutOfRange {
                    record: "UITrack",
                    field: "repeat",
                });
            }
        }
    }
}

impl UITrack {
    /// A track with no explicit size, children, or repetition.
    pub fn simple(kind: UITrackKind) -> Self {
        Self {
            kind,
            value: UILengthPercentage::ZERO,
            scalar: 0.0,
            first_child: 0,
            child_count: 0,
            repeat: UITrackRepeat::zeroed(),
        }
    }

    /// A track sized by an explicit length or percentage.
    pub fn length(value: UILengthPercentage) -> Self {
        Self {
            value,
            ..Self::simple(UITrackKind::Length)
        }
    }

    /// A track sized by a fraction of the free space.
    pub fn fraction(scalar: f32) -> Self {
        Self {
            scalar,
            ..Self::simple(UITrackKind::Fraction)
        }
    }
}
