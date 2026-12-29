//! How much the reader wants to read in a day, and how much of it is done.

use kashkol_services::stats::Totals;
use reading_data::{AppSettings, GoalKind};

const SECONDS_IN_MINUTE: u64 = 60;
/// What can be chosen, of each kind.
const MINUTES: Choices = &[
    (10, "10"),
    (20, "20"),
    (30, "30"),
    (45, "45"),
    (60, "60"),
    (90, "90"),
];
const PAGES: Choices = &[
    (10, "10"),
    (20, "20"),
    (30, "30"),
    (50, "50"),
    (75, "75"),
    (100, "100"),
];

/// Each number with how it is written.
type Choices = &'static [(u32, &'static str)];

/// Today against the goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoalProgress {
    pub kind: GoalKind,
    pub done: u64,
    pub wanted: u64,
}

/// None while there is no goal.
pub fn progress(settings: &AppSettings, today: Totals) -> Option<GoalProgress> {
    let (done, wanted) = match settings.goal {
        GoalKind::Off => return None,
        GoalKind::Minutes => (today.seconds / SECONDS_IN_MINUTE, settings.goal_minutes),
        GoalKind::Pages => (today.pages, settings.goal_pages),
    };
    Some(GoalProgress {
        kind: settings.goal,
        done,
        wanted: u64::from(wanted.max(1)),
    })
}

impl GoalProgress {
    pub fn is_met(&self) -> bool {
        self.done >= self.wanted
    }

    /// "12 of 30 minutes".
    pub fn words(&self) -> String {
        let what = match self.kind {
            GoalKind::Pages => "pages",
            _ => "minutes",
        };
        if self.is_met() {
            format!("Met, {} {what}", self.done)
        } else {
            format!("{} of {} {what}", self.done, self.wanted)
        }
    }
}

const KINDS: [GoalKind; 3] = [GoalKind::Off, GoalKind::Minutes, GoalKind::Pages];

/// The place of the kind of goal among off, minutes and pages.
pub fn kind(settings: &AppSettings) -> Option<usize> {
    KINDS.iter().position(|&kind| kind == settings.goal)
}

pub fn choose_kind(settings: &mut AppSettings, at: usize) {
    settings.goal = KINDS.get(at).copied().unwrap_or(GoalKind::Off);
}

/// What can be chosen for the kind of goal there is, and which of it is.
pub fn choices(settings: &AppSettings) -> Option<(Choices, Option<usize>)> {
    let (list, wanted) = match settings.goal {
        GoalKind::Off => return None,
        GoalKind::Minutes => (MINUTES, settings.goal_minutes),
        GoalKind::Pages => (PAGES, settings.goal_pages),
    };
    Some((list, list.iter().position(|c| c.0 == wanted)))
}

/// Chooses one of [`choices`].
pub fn choose(settings: &mut AppSettings, at: usize) {
    let Some(&(wanted, _)) = choices(settings).and_then(|(list, _)| list.get(at)) else {
        return;
    };
    match settings.goal {
        GoalKind::Off => {}
        GoalKind::Minutes => settings.goal_minutes = wanted,
        GoalKind::Pages => settings.goal_pages = wanted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_at_first_and_then_counts_what_was_chosen() {
        let today = Totals {
            seconds: 12 * SECONDS_IN_MINUTE + 59,
            pages: 31,
        };
        let mut settings = AppSettings::default();
        assert_eq!(progress(&settings, today), None);
        settings.goal = GoalKind::Minutes;
        choose(&mut settings, 2);
        let minutes = progress(&settings, today).unwrap();
        assert_eq!(minutes.words(), "12 of 30 minutes");
        settings.goal = GoalKind::Pages;
        choose(&mut settings, 2);
        let pages = progress(&settings, today).unwrap();
        assert!(pages.is_met());
        assert_eq!(pages.words(), "Met, 31 pages");
        // Each kind keeps its own figure.
        assert_eq!((settings.goal_minutes, settings.goal_pages), (30, 30));
        assert_eq!(choices(&settings), Some((PAGES, Some(2))));
    }
}
