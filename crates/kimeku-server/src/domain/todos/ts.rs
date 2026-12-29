//! `Ts`: `jiff::Timestamp` ↔ `timestamptz` de PostgreSQL (sqlx no trae soporte para jiff).
//! En JSON se serializa como RFC 3339 en UTC.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgArgumentBuffer, PgTypeInfo, PgValueFormat, PgValueRef};
use sqlx::{Decode, Encode, Postgres, Type};

/// 2000-01-01T00:00:00Z en segundos Unix (época de PostgreSQL).
const PG_EPOCH_UNIX: i64 = 946_684_800;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ts(pub Timestamp);

impl Ts {
    pub fn now() -> Self {
        Ts(Timestamp::now())
    }
}

impl From<Timestamp> for Ts {
    fn from(t: Timestamp) -> Self {
        Ts(t)
    }
}

impl Type<Postgres> for Ts {
    fn type_info() -> PgTypeInfo {
        PgTypeInfo::with_name("timestamptz")
    }
}

impl Encode<'_, Postgres> for Ts {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        let since = self
            .0
            .duration_since(Timestamp::from_second(PG_EPOCH_UNIX)?);
        let micros: i64 = since.as_micros().try_into()?;
        Encode::<Postgres>::encode(micros, buf)
    }
    fn size_hint(&self) -> usize {
        8
    }
}

impl<'r> Decode<'r, Postgres> for Ts {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        match value.format() {
            PgValueFormat::Binary => {
                let micros: i64 = Decode::<Postgres>::decode(value)?;
                let t = Timestamp::from_second(PG_EPOCH_UNIX)?
                    .checked_add(SignedDuration::from_micros(micros))?;
                Ok(Ts(t))
            }
            PgValueFormat::Text => {
                // "2026-01-05 09:00:00.123+00"
                let s = value.as_str()?;
                let s = s.replacen(' ', "T", 1);
                let s = if s.ends_with("+00") {
                    format!("{s}:00")
                } else {
                    s
                };
                Ok(Ts(s.parse()?))
            }
        }
    }
}

/// Parsea una fecha RFC 3339 de la API.
pub fn parse_rfc3339(s: &str) -> Option<Ts> {
    if s.len() > 64 {
        return None;
    }
    s.parse::<Timestamp>().ok().map(Ts)
}
