//! Búsqueda global (Cmd+K): procesos, bitácoras, actividades y clientes.
//!
//! - Texto completo con las columnas `search` (tsvector generado) y
//!   `websearch_to_tsquery('spanish', kimeku_unaccent(q))`, más `pg_trgm` sobre el título para
//!   tolerar errores de tipeo.
//! - La autorización se aplica **en el SQL** (réplica de `kimeku_authz`): nunca se trae una fila
//!   que el usuario no pueda ver.
//! - El fragmento (`snippet`) es HTML seguro: todo escapado salvo `<mark>`.

use axum::Json;
use axum::extract::{Query, State};
use kimeku_authz::{Action, Kind, Principal, Resource, Role, can};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::auth::Auth;
use crate::domain::search::{process_visible_internal_sql, safe_snippet};
use crate::domain::todos::hierarchy;
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub const QUERY_MAX: usize = 200;
const QUERY_MIN: usize = 2;
const LIMIT_PER_TYPE: i64 = 20;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(search))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    /// Texto a buscar (2 a 200 caracteres). Admite sintaxis web: `"frase exacta"`, `-excluir`, `or`.
    pub q: Option<String>,
    /// Tipos separados por comas: `process,bitacora,todo,client` (por defecto, todos los permitidos).
    pub types: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SearchHit {
    /// process | bitacora | todo | client
    #[serde(rename = "type")]
    #[sqlx(skip)]
    pub kind: String,
    pub id: String,
    pub title: String,
    /// Fragmento HTML seguro (texto escapado; coincidencias en `<mark>`).
    pub snippet: Option<String>,
    #[sqlx(skip)]
    pub href: String,
    pub score: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SearchResults {
    pub results: Vec<SearchHit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchType {
    Process,
    Bitacora,
    Todo,
    Client,
}

impl SearchType {
    const ALL: [SearchType; 4] = [Self::Process, Self::Bitacora, Self::Todo, Self::Client];

    fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "process" | "processes" => Some(Self::Process),
            "bitacora" | "bitacoras" => Some(Self::Bitacora),
            "todo" | "todos" => Some(Self::Todo),
            "client" | "clients" => Some(Self::Client),
            _ => None,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Process => "process",
            Self::Bitacora => "bitacora",
            Self::Todo => "todo",
            Self::Client => "client",
        }
    }
    fn kind(self) -> Kind {
        match self {
            Self::Process => Kind::Process,
            Self::Bitacora => Kind::Bitacora,
            Self::Todo => Kind::Todo,
            Self::Client => Kind::Client,
        }
    }
    fn href(self, client: bool, id: &str) -> String {
        match (self, client) {
            (Self::Process, false) => format!("/procesos/{id}"),
            (Self::Process, true) => format!("/portal/procesos/{id}"),
            (Self::Todo, false) => format!("/todos/{id}"),
            (Self::Todo, true) => format!("/portal/todos/{id}"),
            (Self::Bitacora, _) => format!("/bitacora/{id}"),
            (Self::Client, _) => format!("/clientes/{id}"),
        }
    }
}

/// Parámetros fijos de todas las consultas:
/// `$1` org, `$2` texto, `$3` usuario, `$4` es ADMIN, `$5` áreas del usuario,
/// `$6` subordinados (text[]), `$7` cliente del usuario (`CLIENT`).
fn type_sql(t: SearchType, client: bool) -> Option<String> {
    let vis = process_visible_internal_sql("p", 3, 4, 5);
    // (alias, FROM, columna título, columna descripción, tsvector, condición de acceso)
    let (alias, from, title, desc, tsv, access): (&str, &str, &str, &str, &str, String) =
        match (t, client) {
            (SearchType::Process, false) => ("p", "processes p", "p.title", "p.description", "p.search", vis.clone()),
            (SearchType::Process, true) => (
                "p",
                "processes p",
                "p.title",
                "p.description",
                "p.search",
                "EXISTS (SELECT 1 FROM process_clients pc WHERE pc.process_id = p.id AND pc.client_id = $7)".into(),
            ),
            (SearchType::Bitacora, false) => (
                "b",
                "bitacoras b",
                "b.title",
                "b.description",
                "b.search",
                format!(
                    "NOT EXISTS (SELECT 1 FROM bitacora_processes bp JOIN processes p ON p.id = bp.process_id
                                 WHERE bp.bitacora_id = b.id AND NOT (p.org_id = $1 AND {vis}))"
                ),
            ),
            (SearchType::Todo, false) => (
                "t",
                "todos t",
                "t.title",
                "t.description",
                "t.search",
                "(t.owner_id = $3 OR t.owner_id = ANY($6) OR $4)".into(),
            ),
            (SearchType::Todo, true) => (
                "t",
                "todos t",
                "t.title",
                "t.description",
                "t.search",
                "(t.visible_to_client AND t.client_id = $7)".into(),
            ),
            (SearchType::Client, false) => (
                "c",
                "clients c",
                "c.name",
                "c.description",
                "(setweight(to_tsvector('spanish', kimeku_unaccent(c.name)), 'A') || \
                  setweight(to_tsvector('spanish', kimeku_unaccent(coalesce(c.description, ''))), 'B'))",
                "true".into(),
            ),
            // Bitácoras y clientes no son visibles para CLIENT.
            (SearchType::Bitacora | SearchType::Client, true) => return None,
        };
    Some(format!(
        "WITH q AS (
             SELECT websearch_to_tsquery('spanish', kimeku_unaccent($2)) AS tsq,
                    websearch_to_tsquery('spanish', $2) || websearch_to_tsquery('spanish', kimeku_unaccent($2)) AS hq,
                    kimeku_unaccent($2) AS uq
         )
         SELECT {alias}.id, {title} AS title,
                NULLIF(ts_headline('spanish',
                    translate(left(coalesce({desc}, ''), 5000), chr(1) || chr(2), ''),
                    q.hq,
                    'StartSel=' || chr(1) || ', StopSel=' || chr(2) || ', MaxWords=25, MinWords=8, MaxFragments=1'), '') AS snippet,
                (ts_rank({tsv}, q.tsq)
                  + GREATEST(similarity(kimeku_unaccent({title}), q.uq), word_similarity(q.uq, kimeku_unaccent({title}))))::float8 AS score
         FROM {from}, q
         WHERE {alias}.org_id = $1
           AND ({tsv} @@ q.tsq OR kimeku_unaccent({title}) % q.uq OR q.uq <% kimeku_unaccent({title}))
           AND {access}
         ORDER BY score DESC, {alias}.id
         LIMIT {LIMIT_PER_TYPE}"
    ))
}

fn parse_types(raw: Option<&str>) -> AppResult<Vec<SearchType>> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(SearchType::ALL.to_vec());
    };
    if raw.len() > 100 {
        return Err(AppError::bad_request("tipos no válidos"));
    }
    let mut out = Vec::new();
    for part in raw.split(',') {
        let t = SearchType::parse(part)
            .ok_or_else(|| AppError::bad_request(format!("tipo no válido: {}", part.trim())))?;
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok(out)
}

fn allowed(p: &Principal, t: SearchType) -> bool {
    can(
        p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: t.kind(),
        },
    )
    .is_ok()
}

/// Busca en todo lo que el usuario puede ver (máximo 20 resultados por tipo).
#[utoipa::path(get, path = "/search", tag = "busqueda", params(SearchQuery),
    responses((status = 200, body = SearchResults), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn search(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(query): Query<SearchQuery>,
) -> AppResult<Json<SearchResults>> {
    let q = query.q.as_deref().unwrap_or("").trim().to_string();
    if q.chars().count() > QUERY_MAX {
        return Err(AppError::bad_request(format!(
            "la búsqueda admite como máximo {QUERY_MAX} caracteres"
        )));
    }
    let types = parse_types(query.types.as_deref())?;
    if q.chars().count() < QUERY_MIN || q.chars().any(char::is_control) {
        return Ok(Json(SearchResults { results: vec![] }));
    }
    let is_client = p.role == Role::Client;
    let client_id = if is_client {
        match &p.client_id {
            Some(c) => Some(c.clone()),
            None => return Ok(Json(SearchResults { results: vec![] })),
        }
    } else {
        None
    };

    let mut conn = state.pool.acquire().await?;
    let subordinates = if !is_client && types.contains(&SearchType::Todo) {
        hierarchy::subordinate_user_ids(&mut conn, &p.org_id, &p.user_id).await?
    } else {
        Vec::new()
    };

    let mut results = Vec::new();
    for t in types {
        if !allowed(&p, t) {
            continue;
        }
        let Some(sql) = type_sql(t, is_client) else {
            continue;
        };
        let rows: Vec<SearchHit> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&p.org_id)
            .bind(&q)
            .bind(&p.user_id)
            .bind(p.is_admin())
            .bind(&p.area_ids)
            .bind(&subordinates)
            .bind(&client_id)
            .fetch_all(&mut *conn)
            .await?;
        results.extend(rows.into_iter().map(|mut h| {
            h.kind = t.as_str().to_string();
            h.href = t.href(is_client, &h.id);
            h.snippet = h.snippet.as_deref().map(safe_snippet);
            h
        }));
    }
    Ok(Json(SearchResults { results }))
}
