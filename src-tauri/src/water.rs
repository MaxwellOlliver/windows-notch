//! The reminder to drink water. The timer runs here, because Windows slows down the timers of a
//! web page it considers hidden.

use std::{sync::Mutex, thread, time::Duration};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, db::now_ms, error::Result, settings::Settings};

const MINUTE: i64 = 60_000;
const LATER: i64 = 10 * MINUTE;

#[derive(Default)]
pub struct Water(Mutex<Timer>);

/// Times are in milliseconds since 1970.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timer {
    /// `None` while reminders are off.
    #[serde(skip)]
    every: Option<i64>,
    /// When the next reminder comes. `None` while reminders are off or one is showing.
    due_at: Option<i64>,
    /// A reminder is showing and waits for an answer.
    waiting: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    Drank,
    Later,
}

impl Timer {
    /// Starts over when the reminder changed, and leaves it alone on any other change.
    fn set(&mut self, every: Option<i64>, now: i64) {
        if every != self.every {
            *self = Self { every, due_at: every.map(|every| now + every), waiting: false };
        }
    }

    fn act(&mut self, action: Action, now: i64) {
        let Some(every) = self.every else { return };
        let wait = match action {
            Action::Drank => every,
            Action::Later => every.min(LATER),
        };
        *self = Self { due_at: Some(now + wait), waiting: false, ..*self };
    }

    /// Returns whether anything changed.
    fn tick(&mut self, now: i64) -> bool {
        let (Some(every), Some(due)) = (self.every, self.due_at) else { return false };
        if now >= due {
            (self.due_at, self.waiting) = (None, true);
            true
        } else if due > now + every {
            // The clock was set back, which would push the reminder far away.
            self.due_at = Some(now + every);
            true
        } else {
            false
        }
    }
}

pub fn apply(app: &AppHandle, settings: &Settings) {
    let every = settings.water_reminder.then(|| i64::from(settings.water_minutes) * MINUTE);
    let timer = {
        let state = app.state::<AppState>();
        let mut timer = state.water.0.lock().unwrap();
        timer.set(every, now_ms());
        timer.clone()
    };
    let _ = app.emit("water", timer);
}

pub fn watch(app: AppHandle) {
    thread::Builder::new()
        .name("water".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            loop {
                let changed = {
                    let mut timer = state.water.0.lock().unwrap();
                    // A reminder nobody can see waits until the notch is back.
                    let due = !state.notch.hidden() && timer.tick(now_ms());
                    due.then(|| timer.clone())
                };
                if let Some(timer) = changed {
                    let _ = app.emit("water", timer);
                }
                thread::sleep(Duration::from_secs(1));
            }
        })
        .expect("could not start the water thread");
}

#[tauri::command]
pub fn get_water(state: State<AppState>) -> Timer {
    state.water.0.lock().unwrap().clone()
}

#[tauri::command]
pub fn water_action(app: AppHandle, state: State<AppState>, action: Action) -> Result<()> {
    let timer = {
        let mut timer = state.water.0.lock().unwrap();
        timer.act(action, now_ms());
        timer.clone()
    };
    app.emit("water", timer)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * MINUTE;

    fn hourly() -> Timer {
        let mut timer = Timer::default();
        timer.set(Some(HOUR), 0);
        timer
    }

    #[test]
    fn reminds_once_and_waits_for_an_answer() {
        let mut timer = hourly();
        assert!(!timer.tick(HOUR - 1));
        assert!(timer.tick(HOUR));
        assert!(timer.waiting);
        assert!(!timer.tick(5 * HOUR));

        timer.act(Action::Drank, 5 * HOUR);
        assert_eq!((timer.waiting, timer.due_at), (false, Some(6 * HOUR)));
    }

    #[test]
    fn later_waits_a_little_but_never_longer_than_usual() {
        let mut timer = hourly();
        timer.tick(HOUR);
        timer.act(Action::Later, HOUR);
        assert_eq!(timer.due_at, Some(HOUR + LATER));

        timer.set(Some(MINUTE), 0);
        timer.act(Action::Later, 0);
        assert_eq!(timer.due_at, Some(MINUTE));
    }

    #[test]
    fn only_a_new_interval_starts_over() {
        let mut timer = hourly();
        timer.set(Some(HOUR), 30 * MINUTE);
        assert_eq!(timer.due_at, Some(HOUR));
        timer.set(Some(2 * HOUR), 30 * MINUTE);
        assert_eq!(timer.due_at, Some(150 * MINUTE));
    }

    #[test]
    fn turning_it_off_clears_the_reminder() {
        let mut timer = hourly();
        timer.tick(HOUR);
        timer.set(None, HOUR);
        timer.act(Action::Drank, HOUR);
        assert!(!timer.tick(9 * HOUR));
        assert_eq!(timer, Timer::default());
    }

    #[test]
    fn setting_the_clock_back_does_not_lose_the_reminder() {
        let mut timer = Timer::default();
        timer.set(Some(HOUR), 100 * HOUR);
        assert!(timer.tick(2 * HOUR));
        assert_eq!(timer.due_at, Some(3 * HOUR));
    }
}
