//! Keep a panel's contents drawn while it slides shut on `SIDE_SPRING`, then release them
//! once the flight has come to rest. The official `packages/app/src/runtime/plugin/side-region.tsx`
//! selects the empty placeholder immediately and has no close machine. Rune holds the
//! last frame only when the panel itself is leaving, to avoid flashing that placeholder.

use std::{cell::RefCell, time::Duration};

use rune::El;

use crate::SessionPane;
use crate::state::{NewTabEntry, ResolvedEntry};
use crate::view::SIDE_REST;

/// The side (including its split) and bottom dock can slide shut independently.
#[derive(Default)]
pub struct Regions {
    pub side: State,
    pub bottom: State,
    /// Only the most recently drawn content for each physical pane.
    paint: [RefCell<Option<Paint>>; 3],
}

impl Regions {
    pub fn region(&self, pane: SessionPane) -> &State {
        if pane == SessionPane::Bottom { &self.bottom } else { &self.side }
    }

    pub fn region_mut(&mut self, pane: SessionPane) -> &mut State {
        if pane == SessionPane::Bottom { &mut self.bottom } else { &mut self.side }
    }

    pub(crate) fn held(&self, session: &str, pane: SessionPane) -> Option<&Tab> {
        self.region(pane).held(session, pane)
    }

    pub fn held_panel(&self, session: &str, pane: SessionPane) -> Option<&ResolvedEntry> {
        match self.held(session, pane)? {
            Tab::Panel(entry) => Some(entry),
            Tab::Launcher(_) => None,
        }
    }

    pub(crate) fn remember_paint(&self, pane: SessionPane, session: &str, view_session: &str, key: &str, content: &El) {
        // Plugin bodies are Rune memo placeholders. Cloning the surrounding element shares
        // the memo rather than copying the terminal grid or the plugin's layout.
        self.paint[pane as usize].replace(Some(Paint {
            session: session.to_owned(),
            view_session: view_session.to_owned(),
            key: key.to_owned(),
            content: content.clone(),
        }));
    }

    pub(crate) fn forget_paint(&self, pane: SessionPane) {
        self.paint[pane as usize].take();
    }

    pub(crate) fn start(&mut self, session_id: String, tab: Tab, at: f64) -> Vec<Effect> {
        let pane = tab.pane();
        let paint = self.paint[pane as usize]
            .get_mut()
            .take()
            .filter(|paint| paint.session == session_id && paint.key == tab.key())
            .map(Box::new);
        self.region_mut(pane).step(Event::LastTabClosed { session_id, tab, paint, at })
    }
}

pub enum Tab {
    Panel(Box<ResolvedEntry>),
    Launcher(NewTabEntry),
}

impl Tab {
    fn pane(&self) -> SessionPane {
        match self {
            Self::Panel(entry) => entry.pane,
            Self::Launcher(entry) => entry.pane,
        }
    }

    fn key(&self) -> &str {
        match self {
            Self::Panel(entry) => &entry.key,
            Self::Launcher(entry) => &entry.id,
        }
    }
}

/// One pane's last drawn content, scoped to both the strip and the page it drew for.
pub struct Paint {
    session: String,
    view_session: String,
    key: String,
    content: El,
}

#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    /// The side panel is sliding shut with its tabs still in the strip.
    Hiding { session_id: String, until: f64 },
    /// The closing panel keeps its last tab until `until` (`PanelsHost::clock`).
    Sliding { session_id: String, tab: Tab, paint: Option<Box<Paint>>, until: f64 },
}

pub enum Event {
    /// A toggle hid the side region without closing its tabs.
    Hidden { session_id: String, at: f64 },
    /// The region's last tab closed at `at`, and its panel started sliding shut.
    LastTabClosed { session_id: String, tab: Tab, paint: Option<Box<Paint>>, at: f64 },
    Frame { clock: f64, still_shut: bool },
}

#[derive(Debug, PartialEq)]
pub enum Effect {
    /// Poll again this long from now, when the flight has come to rest.
    WakeAfter(Duration),
    /// Release the outgoing contents.
    Redraw,
}

impl State {
    pub fn finishes(&self, clock: f64, still_shut: bool) -> bool {
        matches!(self, State::Hiding { until, .. } | State::Sliding { until, .. } if clock >= *until || !still_shut)
    }

    pub fn step(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Hidden { session_id, at } => {
                *self = State::Hiding { session_id, until: at + SIDE_REST };
                vec![Effect::WakeAfter(Duration::from_secs_f64(SIDE_REST))]
            }
            Event::LastTabClosed { session_id, tab, paint, at } => {
                *self = State::Sliding { session_id, tab, paint, until: at + SIDE_REST };
                vec![Effect::WakeAfter(Duration::from_secs_f64(SIDE_REST))]
            }
            Event::Frame { clock, still_shut } if self.finishes(clock, still_shut) => {
                *self = State::Idle;
                vec![Effect::Redraw]
            }
            Event::Frame { .. } => Vec::new(),
        }
    }

    /// The session whose panel is sliding shut.
    pub fn session(&self) -> Option<&str> {
        match self {
            State::Hiding { session_id, .. } | State::Sliding { session_id, .. } => Some(session_id),
            State::Idle => None,
        }
    }

    /// The tab `session`'s `pane` holds while its region slides shut.
    fn held(&self, session: &str, pane: SessionPane) -> Option<&Tab> {
        match self {
            State::Sliding { session_id, tab, .. } if session_id == session && tab.pane() == pane => Some(tab),
            _ => None,
        }
    }

    pub(crate) fn held_paint(&self, view_session: &str) -> Option<El> {
        match self {
            State::Sliding { paint: Some(paint), .. } if paint.view_session == view_session => {
                Some(paint.content.clone().inert())
            }
            _ => None,
        }
    }
}
