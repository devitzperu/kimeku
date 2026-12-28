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

use std::time::Duration;

use chrono::{Datelike, TimeZone};
use jiff::Timestamp;
use rrule::{Frequency, RRuleSet, Tz};

/// Longitud máxima de una regla.
pub const MAX_RRULE_LEN: usize = 500;
/// Máximo de candidatos que se examinan al buscar la siguiente ocurrencia.
pub const MAX_CANDIDATES: usize = 10_000;
/// Tiempo máximo de cálculo de una ocurrencia (fuera del runtime async).
pub const COMPUTE_TIMEOUT: Duration = Duration::from_secs(2);
/// Rango admitido de fechas (vencimiento, alarma, fin de la serie, `DTSTART`):
/// 1970-01-01T00:00:00Z ..= 2100-12-31T23:59:59Z.
pub const MIN_SECOND: i64 = 0;
pub const MAX_SECOND: i64 = 4_133_980_799;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecurrenceError {
    #[error("la regla de recurrencia es demasiado larga")]
    TooLong,
    #[error("regla de recurrencia no válida")]
    Invalid,
    #[error("frecuencia no permitida (mínimo: cada hora)")]
    FrequencyTooHigh,
    #[error("la regla de recurrencia usa una parte no permitida ({0})")]
    Unsupported(&'static str),
    #[error("la regla de recurrencia tiene fechas fuera del rango 1970-2100")]
    OutOfRange,
}

/// ¿Está la fecha dentro del rango admitido (1970-01-01 ..= 2100-12-31)?
pub fn in_range(ts: Timestamp) -> bool {
    (MIN_SECOND..=MAX_SECOND).contains(&ts.as_second())
}

fn chrono_in_range(dt: &chrono::DateTime<Tz>) -> bool {
    (MIN_SECOND..=MAX_SECOND).contains(&dt.timestamp())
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

/// Partes de la regla que se rechazan: multiplican los candidatos por periodo (DoS) y no
/// las usa la interfaz.
const FORBIDDEN_PARTS: &[&str] = &["BYSECOND", "BYMINUTE", "BYSETPOS"];
/// Partes reconocidas (RFC 5545 §3.3.10). Cualquier otra → regla no válida.
const KNOWN_PARTS: &[&str] = &[
    "FREQ",
    "UNTIL",
    "COUNT",
    "INTERVAL",
    "BYHOUR",
    "BYDAY",
    "BYMONTHDAY",
    "BYYEARDAY",
    "BYWEEKNO",
    "BYMONTH",
    "WKST",
];

/// Regla ya separada en líneas y con la línea `RRULE` analizada parte por parte.
struct ParsedRule {
    /// Líneas sin `DTSTART` (una `RRULE:` y, opcionalmente, `EXDATE`/`RDATE`).
    lines: Vec<String>,
    /// `DTSTART` propio de la regla, si lo tenía.
    own_start: Option<String>,
    /// Claves de la `RRULE` (en mayúsculas).
    keys: Vec<String>,
}

/// Analiza el valor de una `RRULE` (`FREQ=...;INTERVAL=...`) por partes `clave=valor`.
fn parse_rrule_value(value: &str) -> Result<Vec<String>, RecurrenceError> {
    let mut keys: Vec<String> = Vec::new();
    let mut freq_seen = false;
    for part in value.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (k, v) = part.split_once('=').ok_or(RecurrenceError::Invalid)?;
        let k = k.trim().to_ascii_uppercase();
        let v = v.trim().to_ascii_uppercase();
        if v.is_empty() || keys.contains(&k) {
            return Err(RecurrenceError::Invalid);
        }
        if let Some(f) = FORBIDDEN_PARTS.iter().find(|f| **f == k) {
            return Err(RecurrenceError::Unsupported(f));
        }
        if !KNOWN_PARTS.contains(&k.as_str()) {
            return Err(RecurrenceError::Invalid);
        }
        if k == "FREQ" {
            freq_seen = true;
            match v.as_str() {
                "SECONDLY" | "MINUTELY" => return Err(RecurrenceError::FrequencyTooHigh),
                "HOURLY" | "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY" => {}
                _ => return Err(RecurrenceError::Invalid),
            }
        }
        keys.push(k);
    }
    if !freq_seen {
        return Err(RecurrenceError::Invalid);
    }
    Ok(keys)
}

/// Normaliza la regla: acepta `FREQ=...`, `RRULE:FREQ=...` y, opcionalmente, una línea
/// `DTSTART` y líneas `EXDATE`/`RDATE`. Exactamente una `RRULE`.
fn split_rule(rule: &str) -> Result<ParsedRule, RecurrenceError> {
    let mut lines = Vec::new();
    let mut own_start = None;
    let mut keys = None;
    for raw in rule.split(['\n', '\r']) {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("DTSTART") {
            if own_start.is_some() {
                return Err(RecurrenceError::Invalid);
            }
            own_start = Some(line.to_string());
            continue;
        }
        if upper.starts_with("EXDATE") || upper.starts_with("RDATE") {
            lines.push(line.to_string());
            continue;
        }
        let value = if let Some(v) = upper.strip_prefix("RRULE:") {
            v.to_string()
        } else if upper.starts_with("FREQ=") || upper.contains(";FREQ=") {
            upper.clone()
        } else {
            return Err(RecurrenceError::Invalid);
        };
        if keys.is_some() {
            return Err(RecurrenceError::Invalid);
        }
        keys = Some(parse_rrule_value(&value)?);
        lines.push(format!("RRULE:{value}"));
    }
    let keys = keys.ok_or(RecurrenceError::Invalid)?;
    Ok(ParsedRule {
        lines,
        own_start,
        keys,
    })
}

/// Serie construida y si admite adelantar el inicio por periodos completos.
struct Built {
    set: RRuleSet,
    fast_forward: bool,
}

fn build(
    rule: &str,
    dtstart: Option<Timestamp>,
    fallback: Timestamp,
) -> Result<Built, RecurrenceError> {
    if rule.len() > MAX_RRULE_LEN {
        return Err(RecurrenceError::TooLong);
    }
    let parsed = split_rule(rule)?;
    let start = match (dtstart, parsed.own_start) {
        (Some(d), _) => {
            if !in_range(d) {
                return Err(RecurrenceError::OutOfRange);
            }
            format!("DTSTART:{}", ical_utc(d))
        }
        (None, Some(own)) => own,
        (None, None) => format!("DTSTART:{}", ical_utc(fallback)),
    };
    let text = format!("{start}\n{}", parsed.lines.join("\n"));
    let set = text
        .parse::<RRuleSet>()
        .map_err(|_| RecurrenceError::Invalid)?;
    if !chrono_in_range(set.get_dt_start()) {
        return Err(RecurrenceError::OutOfRange);
    }
    let [rr] = set.get_rrule().as_slice() else {
        return Err(RecurrenceError::Invalid);
    };
    if rr.get_until().is_some_and(|u| !chrono_in_range(u))
        || set.get_rdate().iter().any(|d| !chrono_in_range(d))
        || set.get_exdate().iter().any(|d| !chrono_in_range(d))
    {
        return Err(RecurrenceError::OutOfRange);
    }
    // Adelantar el inicio por periodos completos conserva exactamente la serie si no hay
    // COUNT (que cuenta desde el inicio) y las partes BY* son filtros que se repiten con
    // el periodo.
    let allowed: &[&str] = match rr.get_freq() {
        Frequency::Hourly | Frequency::Daily => &[
            "FREQ",
            "INTERVAL",
            "UNTIL",
            "WKST",
            "BYHOUR",
            "BYDAY",
            "BYMONTH",
            "BYMONTHDAY",
        ],
        Frequency::Weekly => &["FREQ", "INTERVAL", "UNTIL", "WKST", "BYHOUR", "BYDAY"],
        // Mensual/anual sin BY*: solo si el día del mes existe en todos los meses.
        Frequency::Monthly | Frequency::Yearly if set.get_dt_start().day() <= 28 => {
            &["FREQ", "INTERVAL", "UNTIL", "WKST"]
        }
        _ => &[],
    };
    let fast_forward = parsed.keys.iter().all(|k| allowed.contains(&k.as_str()));
    Ok(Built { set, fast_forward })
}

/// Inicio de la serie adelantado por periodos completos hasta quedar al menos un periodo
/// antes de `after` (o `None` si no conviene o no se puede).
fn advanced_start(set: &RRuleSet, after: &chrono::DateTime<Tz>) -> Option<chrono::DateTime<Tz>> {
    let start = *set.get_dt_start();
    let rr = set.get_rrule().first()?;
    let interval = i64::from(rr.get_interval().max(1));
    let periods = |unit_secs: i64| -> i64 {
        let diff = after.timestamp() - start.timestamp();
        diff / (unit_secs * interval) - 1
    };
    let new_start = match rr.get_freq() {
        Frequency::Hourly => {
            let k = periods(3_600);
            if k < 1 {
                return None;
            }
            start.checked_add_signed(chrono::TimeDelta::try_hours(k * interval)?)?
        }
        Frequency::Daily => {
            let k = periods(86_400);
            if k < 1 {
                return None;
            }
            start.checked_add_days(chrono::Days::new(u64::try_from(k * interval).ok()?))?
        }
        Frequency::Weekly => {
            let k = periods(7 * 86_400);
            if k < 1 {
                return None;
            }
            start.checked_add_days(chrono::Days::new(u64::try_from(k * interval * 7).ok()?))?
        }
        Frequency::Monthly | Frequency::Yearly => {
            let local_after = after.with_timezone(&start.timezone());
            let months = i64::from(local_after.year() - start.year()) * 12
                + i64::from(local_after.month0())
                - i64::from(start.month0());
            let unit = if rr.get_freq() == Frequency::Yearly {
                12
            } else {
                1
            };
            let k = months / (unit * interval) - 1;
            if k < 1 {
                return None;
            }
            start.checked_add_months(chrono::Months::new(
                u32::try_from(k * interval * unit).ok()?,
            ))?
        }
        _ => return None,
    };
    (new_start < *after).then_some(new_start)
}

/// Valida una regla (longitud, sintaxis, partes permitidas, frecuencia mínima y fechas).
pub fn validate(rule: &str) -> Result<(), RecurrenceError> {
    let anchor = Timestamp::from_second(1_767_225_600).unwrap_or(Timestamp::UNIX_EPOCH); // 2026-01-01
    build(rule, None, anchor).map(|_| ())
}

/// Siguiente ocurrencia estrictamente posterior a `after`, o `None`.
///
/// `dtstart`: inicio de la serie (vencimiento de la raíz). `fallback`: inicio si no hay
/// `dtstart` ni `DTSTART` en la regla. Examina como mucho [`MAX_CANDIDATES`] candidatos
/// (tras adelantar el inicio cuando la regla lo permite): si no aparece, `None`.
///
/// Es CPU pura: desde código async usar [`next_occurrence_after_bounded`].
pub fn next_occurrence_after(
    rule: &str,
    dtstart: Option<Timestamp>,
    fallback: Timestamp,
    until: Option<Timestamp>,
    after: Timestamp,
) -> Option<Timestamp> {
    if !in_range(fallback) || until.is_some_and(|u| !in_range(u)) {
        return None;
    }
    // Fracción de segundo del inicio (a milisegundos, como JS): se calcula con segundos
    // enteros y se vuelve a sumar.
    let shift = dtstart
        .map(|d| jiff::SignedDuration::from_millis(i64::from(d.subsec_millisecond())))
        .unwrap_or_default();
    let Built { set, fast_forward } = build(rule, dtstart, fallback).ok()?;
    let after_c = to_chrono(after.checked_sub(shift).ok()?)?;
    let set = match fast_forward
        .then(|| advanced_start(&set, &after_c))
        .flatten()
    {
        Some(new_start) => RRuleSet::new(new_start)
            .set_rrules(set.get_rrule().clone())
            .set_rdates(set.get_rdate().clone())
            .set_exdates(set.get_exdate().clone()),
        None => set,
    };
    let next = set
        .limit()
        .into_iter()
        .take(MAX_CANDIDATES)
        .find(|d| *d > after_c)
        .and_then(from_chrono)?
        .checked_add(shift)
        .ok()?;
    if until.is_some_and(|u| next > u) {
        return None;
    }
    Some(next)
}

/// [`next_occurrence_after`] fuera del runtime (`spawn_blocking`) y con límite de tiempo
/// ([`COMPUTE_TIMEOUT`]). Si se agota el tiempo, `None` (y se avisa en el log).
pub async fn next_occurrence_after_bounded(
    rule: &str,
    dtstart: Option<Timestamp>,
    fallback: Timestamp,
    until: Option<Timestamp>,
    after: Timestamp,
) -> Option<Timestamp> {
    let rule = rule.to_string();
    let task = tokio::task::spawn_blocking(move || {
        next_occurrence_after(&rule, dtstart, fallback, until, after)
    });
    match tokio::time::timeout(COMPUTE_TIMEOUT, task).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "recurrencia: el cálculo falló");
            None
        }
        Err(_) => {
            tracing::warn!("recurrencia: cálculo cancelado por tiempo");
            None
        }
    }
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

    #[test]
    fn range_constants_match_dates() {
        assert_eq!(ts("1970-01-01T00:00:00Z").as_second(), MIN_SECOND);
        assert_eq!(ts("2100-12-31T23:59:59Z").as_second(), MAX_SECOND);
        assert!(in_range(ts("2100-12-31T23:59:59Z")));
        assert!(!in_range(ts("2101-01-01T00:00:00Z")));
        assert!(!in_range(ts("1969-12-31T23:59:59Z")));
    }

    #[test]
    fn dos_rules_are_rejected_by_parts_not_substrings() {
        let minutes: Vec<String> = (0..60).map(|m| m.to_string()).collect();
        let evil = format!(
            "FREQ=HOURLY;BYMINUTE={};BYSECOND={}",
            minutes.join(","),
            minutes.join(",")
        );
        assert!(validate(&evil).is_err());
        assert_eq!(
            validate("FREQ=HOURLY;BYMINUTE=0"),
            Err(RecurrenceError::Unsupported("BYMINUTE"))
        );
        assert_eq!(
            validate("FREQ=DAILY;bysecond=5"),
            Err(RecurrenceError::Unsupported("BYSECOND"))
        );
        assert_eq!(
            validate("FREQ=MONTHLY;BYDAY=MO;BYSETPOS=1"),
            Err(RecurrenceError::Unsupported("BYSETPOS"))
        );
        assert_eq!(
            validate("RRULE:INTERVAL=1;FREQ=SECONDLY"),
            Err(RecurrenceError::FrequencyTooHigh)
        );
        // Sin FREQ, partes desconocidas, repetidas o dos RRULE: no válidas.
        assert_eq!(validate("INTERVAL=2"), Err(RecurrenceError::Invalid));
        assert_eq!(validate("FREQ=DAILY;FOO=1"), Err(RecurrenceError::Invalid));
        assert_eq!(
            validate("FREQ=DAILY;FREQ=WEEKLY"),
            Err(RecurrenceError::Invalid)
        );
        assert_eq!(
            validate("RRULE:FREQ=DAILY\nRRULE:FREQ=WEEKLY"),
            Err(RecurrenceError::Invalid)
        );
        // Un valor que contiene "BYSECOND" como texto no es una parte BYSECOND.
        assert_eq!(
            validate("FREQ=DAILY;X-BYSECOND=1"),
            Err(RecurrenceError::Invalid)
        );
        // Fechas fuera de rango dentro de la regla.
        assert_eq!(
            validate("DTSTART:00010101T000000Z\nRRULE:FREQ=DAILY"),
            Err(RecurrenceError::OutOfRange)
        );
        assert_eq!(
            validate("FREQ=DAILY;UNTIL=21500101T000000Z"),
            Err(RecurrenceError::OutOfRange)
        );
        // La serie con inicio fuera de rango no calcula nada.
        let start = ts("0001-01-01T00:00:00Z");
        let t = std::time::Instant::now();
        assert_eq!(
            next_occurrence_after(
                "FREQ=HOURLY",
                Some(start),
                start,
                None,
                ts("2026-01-01T00:00:00Z")
            ),
            None
        );
        assert!(t.elapsed() < std::time::Duration::from_millis(500));
    }

    #[test]
    fn old_series_compute_fast_with_fast_forward() {
        let start = ts("1970-01-01T09:00:00Z");
        let after = ts("2100-06-15T10:00:00Z");
        let cases: &[(&str, &str)] = &[
            ("FREQ=DAILY", "2100-06-16T09:00:00Z"),
            ("FREQ=HOURLY", "2100-06-15T11:00:00Z"),
            ("FREQ=HOURLY;INTERVAL=7", "2100-06-15T15:00:00Z"),
            ("FREQ=WEEKLY;BYDAY=MO,TH", "2100-06-17T09:00:00Z"),
            ("FREQ=MONTHLY", "2100-07-01T09:00:00Z"),
            ("FREQ=YEARLY", "2101-01-01T09:00:00Z"),
            ("FREQ=DAILY;INTERVAL=3", "2100-06-17T09:00:00Z"),
        ];
        let t = std::time::Instant::now();
        for (rule, expected) in cases {
            let got = next_occurrence_after(rule, Some(start), start, None, after);
            assert_eq!(got, Some(ts(expected)), "{rule}");
        }
        assert!(
            t.elapsed() < std::time::Duration::from_secs(1),
            "demasiado lento: {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn fast_forward_matches_full_iteration() {
        // Mismo resultado con y sin adelantar el inicio (la regla con COUNT alto no adelanta).
        let start = ts("2020-01-31T08:15:00Z");
        for (rule, after) in [
            (
                "FREQ=DAILY;INTERVAL=3;BYDAY=MO,TU,WE",
                "2021-03-04T00:00:00Z",
            ),
            ("FREQ=WEEKLY;INTERVAL=2;BYDAY=FR,SU", "2021-07-04T12:00:00Z"),
            (
                "FREQ=HOURLY;INTERVAL=5;BYHOUR=1,6,11,16,21",
                "2020-11-11T11:11:00Z",
            ),
            ("FREQ=MONTHLY", "2021-05-02T00:00:00Z"),
        ] {
            let fast = next_occurrence_after(rule, Some(start), start, None, ts(after));
            let full = next_occurrence_after(
                &format!("{rule};COUNT=60000"),
                Some(start),
                start,
                None,
                ts(after),
            );
            assert_eq!(fast, full, "{rule}");
            assert!(fast.is_some(), "{rule}");
        }
    }

    #[test]
    fn candidate_cap_returns_none() {
        // Sin adelanto (COUNT) y más de MAX_CANDIDATES ocurrencias antes de `after`.
        let start = ts("1970-01-01T00:00:00Z");
        let t = std::time::Instant::now();
        let got = next_occurrence_after(
            "FREQ=HOURLY;COUNT=1000000",
            Some(start),
            start,
            None,
            ts("2026-01-01T00:00:00Z"),
        );
        assert_eq!(got, None);
        assert!(t.elapsed() < std::time::Duration::from_secs(2));
    }

    #[tokio::test]
    async fn bounded_runs_off_the_runtime() {
        let start = ts("1970-01-01T09:00:00Z");
        let got = next_occurrence_after_bounded(
            "FREQ=DAILY",
            Some(start),
            start,
            None,
            ts("2026-01-05T10:00:00Z"),
        )
        .await;
        assert_eq!(got, Some(ts("2026-01-06T09:00:00Z")));
    }
}
