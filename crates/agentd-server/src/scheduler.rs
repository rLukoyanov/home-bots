use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use cron::Schedule;

use agentd_core::{now_iso, Routine};

use crate::engine;
use crate::error::ApiError;
use crate::events::ThreadEvent;
use crate::state::AppState;

/// Accepts 5-field (`0 9 * * 1-5`), 6-field and 7-field cron; the `cron`
/// crate wants seconds first, so a 5-field expression gets `0 ` prepended.
pub fn normalize_cron(expr: &str) -> Result<String, String> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    match fields.len() {
        5 => Ok(format!("0 {}", fields.join(" "))),
        6 | 7 => Ok(fields.join(" ")),
        n => Err(format!("cron expression must have 5, 6 or 7 fields, got {n}")),
    }
}

pub fn validate_cron(expr: &str) -> Result<(), String> {
    let norm = normalize_cron(expr)?;
    Schedule::from_str(&norm).map(|_| ()).map_err(|e| format!("invalid cron expression: {e}"))
}

pub fn next_run(expr: &str, after: DateTime<Utc>) -> Option<String> {
    let norm = normalize_cron(expr).ok()?;
    let schedule = Schedule::from_str(&norm).ok()?;
    schedule
        .after(&after)
        .next()
        .map(|dt| dt.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// Runs one routine to completion in a fresh thread and records the result.
/// Routines always run without tools, so they cannot block waiting for approval.
pub async fn execute_routine(state: AppState, routine: Routine) -> Result<(), ApiError> {
    let agent = state.store.get_agent(routine.agent_id)?.ok_or_else(|| ApiError::not_found("agent not found"))?;
    let next = if routine.enabled { next_run(&routine.cron_expr, Utc::now()) } else { None };
    let _ = state.store.mark_routine_run(routine.id, &now_iso(), next.as_deref());

    let thread = state.store.create_thread(agent.id, &format!("Routine: {}", routine.name))?;
    state.store.add_message(thread.id, "user", &routine.prompt)?;
    let run = state.store.start_routine_run(routine.id, Some(thread.id))?;
    let turn_id = format!("routine-{}", run.id);
    state.broadcast(thread.id, ThreadEvent::TurnStarted { thread_id: thread.id, turn_id: turn_id.clone() }).await;

    match engine::run_routine_prompt(&state, &agent, thread.id, &routine.prompt).await {
        Ok(text) => {
            let message = if text.trim().is_empty() { None } else { state.store.add_message(thread.id, "assistant", &text).ok() };
            state.store.finish_routine_run(run.id, "done", &text)?;
            state
                .broadcast(thread.id, ThreadEvent::Done { thread_id: thread.id, turn_id, stop_reason: "end_turn".into(), message })
                .await;
            Ok(())
        }
        Err(e) => {
            state.store.finish_routine_run(run.id, "error", &e.message)?;
            state.broadcast(thread.id, ThreadEvent::Error { thread_id: thread.id, turn_id, error: e.message.clone() }).await;
            Err(e)
        }
    }
}

/// Checks due routines every 10 seconds and starts each one in the background.
pub fn spawn_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(10));
        loop {
            ticker.tick().await;
            let due = match state.store.due_routines(&now_iso()) {
                Ok(v) => v,
                Err(e) => {
                    tracing::error!(error = %e, "scheduler query failed");
                    continue;
                }
            };
            for routine in due {
                // Move next_run_at before spawning so the same routine is not dispatched twice.
                let next = next_run(&routine.cron_expr, Utc::now());
                let _ = state.store.mark_routine_run(routine.id, &now_iso(), next.as_deref());
                let st = state.clone();
                tokio::spawn(async move {
                    if let Err(e) = execute_routine(st, routine).await {
                        tracing::error!(error = %e.message, "routine run failed");
                    }
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone, Timelike, Weekday};

    #[test]
    fn normalize_cron_adds_seconds_prefix_to_five_fields() {
        assert_eq!(normalize_cron("0 9 * * 1-5").unwrap(), "0 0 9 * * 1-5");
    }

    #[test]
    fn normalize_cron_keeps_six_fields_unchanged() {
        assert_eq!(normalize_cron("0 0 9 * * 1-5").unwrap(), "0 0 9 * * 1-5");
    }

    #[test]
    fn normalize_cron_keeps_seven_fields_unchanged() {
        assert_eq!(normalize_cron("0 0 9 * * 1-5 2026").unwrap(), "0 0 9 * * 1-5 2026");
    }

    #[test]
    fn rejects_wrong_field_count() {
        assert!(validate_cron("0 9 * *").is_err());
        assert!(validate_cron("not a cron").is_err());
        assert!(validate_cron("0 9 * * *").is_ok());
    }

    #[test]
    fn morning_brief_lands_on_a_weekday_morning() {
        let after = Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap(); // Monday noon
        let next = next_run("0 9 * * 1-5", after).unwrap();
        let dt = DateTime::parse_from_rfc3339(&next).unwrap();
        assert_eq!(dt.hour(), 9);
        assert_eq!(dt.minute(), 0);
        assert!(matches!(dt.weekday(), Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri));
        assert!(dt > after);
    }
}
