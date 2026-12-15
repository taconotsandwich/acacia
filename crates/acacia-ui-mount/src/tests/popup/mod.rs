//! A popup is arithmetic and a list, and nothing else.
//!
//! `placement.rs` pins where one popup lands against an anchor inside a
//! viewport: the side and alignment it asked for, the gap along that side, the
//! flip when the side it asked for has no room, and the shift that brings what
//! is left of the box into view.
//!
//! `layer.rs` pins the list the instance keeps -- what opening and closing
//! report, and the order they are held in -- together with the half of the
//! plan that is about what does not happen: a document with a popup open is
//! the same document as one with none, the same length, the same parents, and
//! the same identities.

use std::sync::Arc;

use acacia_ui_api::{UILengthPercentage, UILengthPercentageUnit, UIPopupAlignment};

use crate::popup::UIPopupBehavior;

use super::*;

/// A length in pixels.
fn px(value: f32) -> UILengthPercentage {
    UILengthPercentage {
        value,
        unit: UILengthPercentageUnit::Px,
    }
}

/// A length as a percentage.
fn percent(value: f32) -> UILengthPercentage {
    UILengthPercentage {
        value,
        unit: UILengthPercentageUnit::Percent,
    }
}

/// Open on `side`, lined up by `alignment`, hard against the anchor.
fn placement(side: UIPopupSide, alignment: UIPopupAlignment) -> UIPopupPlacement {
    UIPopupPlacement {
        side,
        alignment,
        offset: px(0.0),
    }
}

/// [`placement`] with a gap between the anchor and the popup.
fn spaced(side: UIPopupSide, offset: UILengthPercentage) -> UIPopupPlacement {
    UIPopupPlacement {
        side,
        alignment: UIPopupAlignment::Start,
        offset,
    }
}

/// A popup that owns nothing and dismisses on nothing, which is what the
/// layer's own behaviour is measured against.
fn plain() -> UIPopupBehavior {
    UIPopupBehavior::default()
}

include!("placement.rs");
include!("layer.rs");
include!("authored.rs");
include!("title.rs");
