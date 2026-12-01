//! The view model: everything the canvas shows, independent of the
//! conversion engine and the VR runtime.

use crate::geom::Point;
use crate::layout::{GRID_CELLS, HitContext, Layer, STRIP_SLOTS, Target};

/// Shift key state (design Section 3.4: one-shot, double press locks).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShiftState {
    #[default]
    Off,
    /// The next character is shifted.
    Once,
    /// Every character is shifted until Shift is pressed again.
    Locked,
}

/// How a composition segment is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SegmentLook {
    /// No conversion attribute.
    Plain,
    /// Composing or converted text that is not focused: thin underline.
    Composing,
    /// The focused conversion segment: bold underline and a highlight.
    Focused,
}

/// One segment of the composition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentView {
    pub text: String,
    pub look: SegmentLook,
}

/// The preview bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewView {
    /// Text before the cursor in the target field, drawn dimmed.
    pub context: String,
    pub segments: Vec<SegmentView>,
    /// Caret position in characters within the segments.
    pub caret: Option<usize>,
}

impl PreviewView {
    pub fn is_empty(&self) -> bool {
        self.context.is_empty() && self.segments.iter().all(|s| s.text.is_empty())
    }

    pub fn has_composition(&self) -> bool {
        self.segments.iter().any(|s| !s.text.is_empty())
    }
}

/// One candidate button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateView {
    pub text: String,
    pub annotation: Option<String>,
    /// The engine's focused candidate.
    pub focused: bool,
}

/// Conversion engine status shown in the top bar (design Section 3.7).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EngineStatus {
    /// Japanese conversion is starting.
    #[default]
    Starting,
    /// Japanese conversion works.
    Ready,
    /// Japanese conversion is unavailable; typing goes in directly.
    Direct,
}

/// Where committed text goes (the mode badge).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeliveryMode {
    /// To the focused window (Generic mode).
    #[default]
    Generic,
    /// To an application that speaks TRIMASEL's local protocol.
    Astarot,
}

/// Placement mode label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlacementView {
    #[default]
    Playspace,
    Head,
    Hand,
}

/// A laser cursor drawn on the canvas (desktop preview and snapshots only;
/// in VR the cursors are separate small overlays).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reticle {
    /// `0` left hand, `1` right hand.
    pub hand: usize,
    pub point: Point,
}

/// Everything the keyboard canvas shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyboardView {
    pub layer: Layer,
    pub shift: ShiftState,
    pub grid_open: bool,
    /// Hovered element per hand (index 0 left, 1 right).
    pub hover: [Option<Target>; 2],
    /// Press-locked element per hand.
    pub pressed: [Option<Target>; 2],
    pub preview: PreviewView,
    /// Candidates of the current page.
    pub candidates: Vec<CandidateView>,
    /// `true` while digit keys pick candidates (conversion is active).
    pub digits_select: bool,
    /// The draft was kept when the keyboard was closed (D6).
    pub draft_kept: bool,
    pub engine: EngineStatus,
    pub delivery: DeliveryMode,
    pub placement: PlacementView,
    pub reticles: Vec<Reticle>,
}

impl KeyboardView {
    /// `More` is shown when the strip cannot show every candidate, or to
    /// close the grid.
    pub fn more_enabled(&self) -> bool {
        self.grid_open || self.candidates.len() > STRIP_SLOTS
    }

    /// What the laser can hit in this state.
    pub fn hit_context(&self) -> HitContext {
        HitContext {
            strip_candidates: if self.grid_open {
                0
            } else {
                self.candidates.len().min(STRIP_SLOTS)
            },
            more_enabled: self.more_enabled(),
            grid_open: self.grid_open,
            grid_candidates: self.candidates.len().min(GRID_CELLS),
        }
    }
}
