//! Recurrencia de actividades (RRULE, RFC 5545) con el crate `rrule`.
//!
//! Paridad con la v0.1 (`src/lib/todo-recurrence.ts`, librería `rrule` de JS):
//! - El inicio de la serie (`DTSTART`) es la fecha de vencimiento de la actividad raíz y,
//!   como en rrule.js, **prevalece** sobre un `DTSTART` escrito en la regla; este solo se usa
//!   si la serie no tiene fecha.
//! - Todo se calcula en UTC (rrule.js trabaja con fechas "flotantes" tratadas como UTC).
//! - "Siguiente ocurrencia después de X" es estricta (`after(x, inc = false)`).
//! - Si hay `rrule_until` y la siguiente ocurrencia es posterior, no hay siguiente.
//! - Las ocurrencias conservan la fracción de segundo (milisegundos) del inicio, como rrule.js.
//!
//! Diferencia: si la serie no tiene fecha (`due_at` nulo), rrule.js usaba "ahora" como
//! inicio; aquí se usa un ancla estable (la fecha de creación de la raíz), que pasa el
//! llamador.

use chrono::TimeZone;
use jiff::Timestamp;
use rrule::{RRuleSet, Tz};

/// Longitud máxima de una regla.
pub const MAX_RRULE_LEN: usize = 500;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecurrenceError {
    #[error("la regla de recurrencia es demasiado larga")]
    TooLong,
    #[error("regla de recurrencia no válida")]
    Invalid,
    #[error("frecuencia no permitida (mínimo: cada hora)")]
    FrequencyTooHigh,
}

fn to_chrono(ts: Timestamp) -> Option<chrono::DateTime<Tz>> {
    Tz::UTC.timestamp_opt(ts.as_second(), 0).single()
}

fn from_chrono(dt: chrono::DateTime<Tz>) -> Option<Timestamp> {
    Timestamp::from_second(dt.timestamp()).ok()
}

fn ical_utc(ts: Timestamp) -> String {
    ts.strftime("%Y%m%dT%H%M%SZ").to_string()
}

/// Normaliza la regla: acepta `FREQ=...`, `RRULE:FREQ=...` y, opcionalmente, una línea `DTSTART`.
/// Devuelve las líneas sin `DTSTART` y el `DTSTART` propio si lo tenía.
fn split_rule(rule: &str) -> Result<(Vec<String>, Option<String>), RecurrenceError> {
    let mut lines = Vec::new();
    let mut dtstart = None;
    for raw in rule.split(['\n', '\r']) {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("DTSTART") {
            if dtstart.is_some() {
                return Err(RecurrenceError::Invalid);
            }
            dtstart = Some(line.to_string());
        } else if upper.starts_with("RRULE:")
            || upper.starts_with("EXDATE")
            || upper.starts_with("RDATE")
        {
            lines.push(line.to_string());
        } else if upper.starts_with("FREQ=") || upper.contains(";FREQ=") {
            lines.push(format!("RRULE:{line}"));
        } else {
            return Err(RecurrenceError::Invalid);
        }
    }
    if !lines
        .iter()
        .any(|l| l.to_ascii_uppercase().starts_with("RRULE:"))
    {
        return Err(RecurrenceError::Invalid);
    }
    Ok((lines, dtstart))
}

fn build(
    rule: &str,
    dtstart: Option<Timestamp>,
    fallback: Timestamp,
) -> Result<RRuleSet, RecurrenceError> {
    if rule.len() > MAX_RRULE_LEN {
        return Err(RecurrenceError::TooLong);
    }
    let (lines, own_start) = split_rule(rule)?;
    for l in &lines {
        let u = l.to_ascii_uppercase();
        if u.contains("FREQ=SECONDLY") || u.contains("FREQ=MINUTELY") {
            return Err(RecurrenceError::FrequencyTooHigh);
        }
    }
    let start = match (dtstart, own_start) {
        (Some(d), _) => format!("DTSTART:{}", ical_utc(d)),
        (None, Some(own)) => own,
        (None, None) => format!("DTSTART:{}", ical_utc(fallback)),
    };
    let text = format!("{start}\n{}", lines.join("\n"));
    text.parse::<RRuleSet>()
        .map_err(|_| RecurrenceError::Invalid)
}

/// Valida una regla (longitud, sintaxis y frecuencia mínima).
pub fn validate(rule: &str) -> Result<(), RecurrenceError> {
    let anchor = Timestamp::from_second(1_767_225_600).unwrap_or(Timestamp::UNIX_EPOCH); // 2026-01-01
    build(rule, None, anchor).map(|_| ())
}

/// Siguiente ocurrencia estrictamente posterior a `after`, o `None`.
///
/// `dtstart`: inicio de la serie (vencimiento de la raíz). `fallback`: inicio si no hay
/// `dtstart` ni `DTSTART` en la regla.
pub fn next_occurrence_after(
    rule: &str,
    dtstart: Option<Timestamp>,
    fallback: Timestamp,
    until: Option<Timestamp>,
    after: Timestamp,
) -> Option<Timestamp> {
    // Fracción de segundo del inicio (a milisegundos, como JS): se calcula con segundos
    // enteros y se vuelve a sumar.
    let shift = dtstart
        .map(|d| jiff::SignedDuration::from_millis(i64::from(d.subsec_millisecond())))
        .unwrap_or_default();
    let set = build(rule, dtstart, fallback).ok()?;
    let after_c = to_chrono(after.checked_sub(shift).ok()?)?;
    // `all` es inclusivo con `after`: se piden 2 y se toma la primera estrictamente posterior.
    let result = set.after(after_c).all(2);
    let next = result
        .dates
        .into_iter()
        .find(|d| *d > after_c)
        .and_then(from_chrono)?
        .checked_add(shift)
        .ok()?;
    if until.is_some_and(|u| next > u) {
        return None;
    }
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    // Valores esperados generados con rrule.js 2.8.1 (la librería de la v0.1):
    //   rrulestr(rule, { dtstart }).after(after, false), con el límite de rruleUntil.
    #[test]
    fn parity_with_rrule_js() {
        type Case<'a> = (&'a str, &'a str, Option<&'a str>, &'a str, Option<&'a str>);
        let cases: &[Case] = &[
            // (regla, dtstart, until, after, esperado)
            (
                "FREQ=DAILY",
                "2026-01-05T09:00:00Z",
                None,
                "2026-01-05T09:00:00Z",
                Some("2026-01-06T09:00:00Z"),
            ),
            (
                "FREQ=DAILY",
                "2026-01-05T09:00:00Z",
                None,
                "2026-01-05T08:59:59Z",
                Some("2026-01-05T09:00:00Z"),
            ),
            (
                "RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR",
                "2026-01-05T14:30:00Z",
                None,
                "2026-01-07T15:00:00Z",
                Some("2026-01-09T14:30:00Z"),
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=31",
                "2026-01-31T10:00:00Z",
                None,
                "2026-01-31T10:00:00Z",
                Some("2026-03-31T10:00:00Z"),
            ),
            (
                "FREQ=DAILY;COUNT=3",
                "2026-01-05T09:00:00Z",
                None,
                "2026-01-07T09:00:00Z",
                None,
            ),
            (
                "FREQ=DAILY",
                "2026-01-05T09:00:00Z",
                Some("2026-01-06T12:00:00Z"),
                "2026-01-06T09:00:00Z",
                None,
            ),
            (
                "FREQ=DAILY;INTERVAL=2",
                "2026-01-05T09:00:00Z",
                None,
                "2026-02-01T00:00:00Z",
                Some("2026-02-02T09:00:00Z"),
            ),
            // el vencimiento prevalece sobre el DTSTART de la regla
            (
                "DTSTART:20260101T080000Z\nRRULE:FREQ=WEEKLY",
                "2026-03-10T00:00:00Z",
                None,
                "2026-01-01T08:00:00Z",
                Some("2026-03-10T00:00:00Z"),
            ),
            (
                "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29",
                "2024-02-29T12:00:00Z",
                None,
                "2024-02-29T12:00:00Z",
                Some("2028-02-29T12:00:00Z"),
            ),
            (
                "FREQ=HOURLY;INTERVAL=6",
                "2026-01-05T00:00:00Z",
                None,
                "2026-01-05T13:00:00Z",
                Some("2026-01-05T18:00:00Z"),
            ),
            (
                "FREQ=DAILY;UNTIL=20260107T090000Z",
                "2026-01-05T09:00:00Z",
                None,
                "2026-01-07T09:00:00Z",
                None,
            ),
            (
                "FREQ=WEEKLY;BYDAY=TU",
                "2026-01-05T09:00:00Z",
                None,
                "2026-01-01T00:00:00Z",
                Some("2026-01-06T09:00:00Z"),
            ),
        ];
        for (rule, start, until, after, expected) in cases {
            let got =
                next_occurrence_after(rule, Some(ts(start)), ts(start), until.map(ts), ts(after));
            assert_eq!(got, expected.map(ts), "regla {rule:?} after {after}");
        }
    }

    #[test]
    fn milliseconds_are_kept_like_rrule_js() {
        let start = ts("2026-01-05T09:00:00.750Z");
        let got = next_occurrence_after(
            "FREQ=DAILY",
            Some(start),
            start,
            None,
            ts("2026-01-05T10:00:00Z"),
        );
        assert_eq!(got, Some(ts("2026-01-06T09:00:00.750Z")));
    }

    #[test]
    fn rule_dtstart_used_when_series_has_no_date() {
        let got = next_occurrence_after(
            "DTSTART:20260101T080000Z\nRRULE:FREQ=WEEKLY",
            None,
            ts("2026-06-01T00:00:00Z"),
            None,
            ts("2026-01-01T08:00:00Z"),
        );
        assert_eq!(got, Some(ts("2026-01-08T08:00:00Z")));
        // sin DTSTART: se usa el ancla
        let got = next_occurrence_after(
            "FREQ=DAILY",
            None,
            ts("2026-06-01T07:00:00Z"),
            None,
            ts("2026-06-03T10:00:00Z"),
        );
        assert_eq!(got, Some(ts("2026-06-04T07:00:00Z")));
    }

    #[test]
    fn validation() {
        assert!(validate("FREQ=DAILY").is_ok());
        assert!(validate("RRULE:FREQ=WEEKLY;BYDAY=MO").is_ok());
        assert_eq!(
            validate("FREQ=MINUTELY"),
            Err(RecurrenceError::FrequencyTooHigh)
        );
        assert_eq!(validate("hola"), Err(RecurrenceError::Invalid));
        assert_eq!(validate("FREQ=FOO"), Err(RecurrenceError::Invalid));
        assert_eq!(validate(""), Err(RecurrenceError::Invalid));
        assert_eq!(
            validate(&format!("FREQ=DAILY;{}", "X".repeat(600))),
            Err(RecurrenceError::TooLong)
        );
    }
}
