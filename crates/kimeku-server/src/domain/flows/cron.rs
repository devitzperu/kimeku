//! Disparadores cron de flows: validación de expresiones y cálculo de ocurrencias.
//!
//! Formato del disparador (en `flow_definitions.triggers`):
//! `{"type": "cron", "config": {"expression": "<5 campos>", "timezone": "<IANA, por defecto UTC>"}}`.
//!
//! - Expresión de **5 campos** (minuto hora día-mes mes día-semana) o un alias
//!   (`@hourly`, `@daily`, `@weekly`, `@monthly`, `@yearly`). No se admiten segundos ni años:
//!   el intervalo mínimo es 1 minuto.
//! - La zona horaria se valida con la base de datos IANA (`jiff`); las ocurrencias se calculan
//!   en esa zona (los cambios de hora los resuelve `croner`: una hora repetida se ejecuta una
//!   vez y una hora inexistente se ejecuta en la primera hora válida).
//! - Cada disparador se identifica por una clave derivada de su contenido
//!   ([`trigger_key`]), así no hace falta que el cliente gestione ids: cambiar la expresión
//!   o la zona es un disparador nuevo.
//!
//! La programación (próxima ejecución por disparador) vive en `flow_cron_triggers`; ver
//! `jobs::flow_scheduler`.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Digest;
use utoipa::ToSchema;

/// Máximo de disparadores cron por flow.
pub const MAX_CRON_TRIGGERS: usize = 10;
pub const MAX_EXPRESSION_LEN: usize = 120;
pub const MAX_TIMEZONE_LEN: usize = 64;
/// Intervalo mínimo entre ejecuciones.
pub const MIN_INTERVAL: SignedDuration = SignedDuration::from_secs(60);
pub const DEFAULT_TIMEZONE: &str = "UTC";

/// Configuración de un disparador cron.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CronConfig {
    /// Expresión de 5 campos (`min hora día mes día-semana`) o alias (`@daily`…).
    #[schema(example = "0 9 * * 1-5")]
    pub expression: String,
    /// Zona horaria IANA (por defecto `UTC`).
    #[serde(default = "default_tz")]
    #[schema(example = "America/Lima")]
    pub timezone: String,
}

fn default_tz() -> String {
    DEFAULT_TIMEZONE.into()
}

/// Expresión cron ya validada.
#[derive(Debug, Clone)]
pub struct Schedule {
    cron: croner::Cron,
    tz: TimeZone,
    /// Expresión normalizada (espacios simples).
    pub expression: String,
    pub timezone: String,
}

/// Normaliza los espacios de la expresión.
pub fn normalize_expression(expr: &str) -> String {
    expr.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parser() -> croner::parser::CronParser {
    croner::parser::CronParser::builder()
        .seconds(croner::parser::Seconds::Disallowed)
        .year(croner::parser::Year::Disallowed)
        .build()
}

/// Valida la expresión y la zona horaria. El error es apto para el cliente.
pub fn parse(expression: &str, timezone: &str) -> Result<Schedule, String> {
    let expression = normalize_expression(expression);
    if expression.is_empty() {
        return Err("falta la expresión cron".into());
    }
    if expression.chars().count() > MAX_EXPRESSION_LEN {
        return Err(format!(
            "la expresión cron admite como máximo {MAX_EXPRESSION_LEN} caracteres"
        ));
    }
    let timezone = timezone.trim();
    let timezone = if timezone.is_empty() {
        DEFAULT_TIMEZONE
    } else {
        timezone
    };
    if timezone.len() > MAX_TIMEZONE_LEN {
        return Err("zona horaria no válida".into());
    }
    let fields = expression.split(' ').count();
    if !expression.starts_with('@') && fields > 5 {
        return Err(
            "expresión cron demasiado frecuente: el intervalo mínimo es 1 minuto (usa 5 campos, sin segundos)"
                .into(),
        );
    }
    if !expression.starts_with('@') && fields < 5 {
        return Err("la expresión cron debe tener 5 campos: minuto hora día mes día-semana".into());
    }
    let cron = parser()
        .parse(&expression)
        .map_err(|e| format!("expresión cron no válida: {e}"))?;
    let tz =
        TimeZone::get(timezone).map_err(|_| format!("zona horaria desconocida: {timezone}"))?;
    let s = Schedule {
        cron,
        tz,
        expression,
        timezone: timezone.to_string(),
    };
    // Debe tener próximas ejecuciones (p. ej. `0 0 30 2 *` no ocurre nunca) y respetar el
    // intervalo mínimo (garantizado por la resolución de minutos; se comprueba igualmente).
    let runs = s.next_runs(Timestamp::now(), 5);
    if runs.is_empty() {
        return Err("la expresión cron no tiene próximas ejecuciones".into());
    }
    if runs
        .windows(2)
        .any(|w| w[1].duration_since(w[0]) < MIN_INTERVAL)
    {
        return Err("expresión cron demasiado frecuente: el intervalo mínimo es 1 minuto".into());
    }
    Ok(s)
}

impl Schedule {
    /// Primera ocurrencia estrictamente posterior a `t`.
    pub fn next_after(&self, t: Timestamp) -> Option<Timestamp> {
        let z = t.to_zoned_datetime(self.tz.clone());
        self.cron
            .find_next_occurrence(&z, false)
            .ok()
            .map(|z| z.timestamp())
    }

    /// Última ocurrencia anterior o igual a `t`.
    pub fn latest_at_or_before(&self, t: Timestamp) -> Option<Timestamp> {
        // Las ocurrencias caen en minutos exactos: se trunca a segundos para que `inclusive`
        // reconozca la ocurrencia de este mismo instante.
        let t = Timestamp::from_second(t.as_second()).ok()?;
        let z = t.to_zoned_datetime(self.tz.clone());
        self.cron
            .find_previous_occurrence(&z, true)
            .ok()
            .map(|z| z.timestamp())
    }

    /// Las `n` próximas ocurrencias después de `t`.
    pub fn next_runs(&self, t: Timestamp, n: usize) -> Vec<Timestamp> {
        let mut out = Vec::with_capacity(n);
        let mut cur = t;
        while out.len() < n {
            match self.next_after(cur) {
                Some(next) if next > cur => {
                    out.push(next);
                    cur = next;
                }
                _ => break,
            }
        }
        out
    }

    /// Clave estable del disparador.
    pub fn key(&self) -> String {
        trigger_key(&self.expression, &self.timezone)
    }
}

/// Clave estable de un disparador cron: SHA-256 (hex, 32 caracteres) de la expresión
/// normalizada y la zona horaria.
pub fn trigger_key(expression: &str, timezone: &str) -> String {
    let mut h = sha2::Sha256::new();
    h.update(normalize_expression(expression).as_bytes());
    h.update([0u8]);
    h.update(timezone.trim().as_bytes());
    hex::encode(h.finalize())[..32].to_string()
}

/// Disparadores cron de una definición ya validada (JSON de `flow_definitions.triggers`).
/// Los que no se puedan interpretar se omiten (la definición se valida al guardar).
pub fn schedules_from_triggers(triggers: &Value) -> Vec<Schedule> {
    let Some(arr) = triggers.as_array() else {
        return vec![];
    };
    arr.iter()
        .filter(|t| t.get("type").and_then(Value::as_str) == Some("cron"))
        .filter_map(|t| serde_json::from_value::<CronConfig>(t.get("config")?.clone()).ok())
        .filter_map(|c| parse(&c.expression, &c.timezone).ok())
        .collect()
}

/// Formatea un instante como RFC 3339 en UTC (con `Z`).
pub fn rfc3339(t: Timestamp) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn accepts_five_fields_and_aliases() {
        assert!(parse("0 9 * * 1-5", "UTC").is_ok());
        assert!(parse("*/5  *  * * *", "America/Lima").is_ok());
        assert!(parse("@daily", "").is_ok());
        assert_eq!(
            parse(" 0  9 * * * ", "UTC").unwrap().expression,
            "0 9 * * *"
        );
    }

    #[test]
    fn rejects_invalid() {
        assert!(parse("", "UTC").is_err());
        assert!(parse("61 * * * *", "UTC").is_err());
        assert!(parse("* * *", "UTC").is_err());
        assert!(parse("0 0 30 2 *", "UTC").is_err());
        assert!(parse("0 9 * * *", "Marte/Olympus").is_err());
        let e = parse("*/10 * * * * *", "UTC").unwrap_err();
        assert!(e.contains("frecuente"), "{e}");
    }

    #[test]
    fn occurrences_in_timezone() {
        // 09:00 en Lima (UTC-5) = 14:00 UTC.
        let s = parse("0 9 * * *", "America/Lima").unwrap();
        let now = ts("2026-06-01T12:00:00Z");
        assert_eq!(s.next_after(now), Some(ts("2026-06-01T14:00:00Z")));
        assert_eq!(
            s.next_runs(now, 3),
            vec![
                ts("2026-06-01T14:00:00Z"),
                ts("2026-06-02T14:00:00Z"),
                ts("2026-06-03T14:00:00Z")
            ]
        );
        assert_eq!(
            s.latest_at_or_before(ts("2026-06-01T14:00:00Z")),
            Some(ts("2026-06-01T14:00:00Z"))
        );
        assert_eq!(
            s.latest_at_or_before(ts("2026-06-01T13:59:59Z")),
            Some(ts("2026-05-31T14:00:00Z"))
        );
    }

    #[test]
    fn key_is_stable_and_normalized() {
        assert_eq!(
            trigger_key("0 9 * * *", "UTC"),
            trigger_key(" 0  9 * * * ", "UTC")
        );
        assert_ne!(
            trigger_key("0 9 * * *", "UTC"),
            trigger_key("0 9 * * *", "Europe/Madrid")
        );
        assert_eq!(trigger_key("0 9 * * *", "UTC").len(), 32);
    }
}
