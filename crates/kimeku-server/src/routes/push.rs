//! Suscripciones Web Push (alarmas de actividades). Solo usuarios internos.
//!
//! - El endpoint debe ser https y de un servicio de push conocido (evita SSRF desde la
//!   tarea de alarmas).
//! - Una suscripción pertenece a un único usuario: si el mismo endpoint ya existía para otra
//!   persona **de la misma organización** (mismo navegador, otra sesión), se borra y se crea
//!   para el usuario actual. Si pertenece a alguien de **otra** organización, 409 genérico
//!   (no se puede borrar ni secuestrar la suscripción de otra organización).

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use kimeku_authz::{Action, Kind, Principal, Resource, can};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::auth::Auth;
use crate::domain::flows::store::finish_tx;
use crate::domain::todos::webpush;
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

/// Máximo de suscripciones por usuario (se descartan las más antiguas).
pub const MAX_SUBSCRIPTIONS_PER_USER: i64 = 20;
const USER_AGENT_MAX: usize = 500;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(vapid_public_key))
        .routes(routes!(subscribe, unsubscribe))
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VapidPublicKey {
    /// `false` si el servidor no tiene VAPID configurado (no hay alarmas push).
    pub enabled: bool,
    /// Clave pública VAPID (base64url) para `pushManager.subscribe({applicationServerKey})`.
    pub public_key: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SubscriptionKeys {
    pub p256dh: String,
    pub auth: String,
}

/// Lo que devuelve `PushSubscription.toJSON()` en el navegador (más el user agent).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionInput {
    pub endpoint: String,
    pub keys: SubscriptionKeys,
    #[serde(default)]
    pub user_agent: Option<String>,
    /// Ignorado (lo envía `toJSON()`).
    #[serde(default)]
    #[schema(value_type = Option<i64>)]
    pub expiration_time: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UnsubscribeInput {
    pub endpoint: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SubscriptionCreated {
    pub id: String,
}

fn require_internal(p: &Principal) -> AppResult<()> {
    if !p.role.is_internal() {
        return Err(AppError::Forbidden);
    }
    // Las alarmas son de actividades: mismo permiso que crear una.
    can(
        p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Todo,
        },
    )?;
    Ok(())
}

/// Clave pública VAPID del servidor.
#[utoipa::path(get, path = "/push/vapid-public-key", tag = "push",
    responses((status = 200, body = VapidPublicKey), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn vapid_public_key(
    State(state): State<AppState>,
    Auth(p): Auth,
) -> AppResult<Json<VapidPublicKey>> {
    require_internal(&p)?;
    let key = match webpush::vapid_from_config(&state.config) {
        Some(Ok(k)) => Some(k.public_key_b64().to_string()),
        Some(Err(_)) => {
            tracing::warn!("claves VAPID mal configuradas: Web Push desactivado");
            None
        }
        None => None,
    };
    Ok(Json(VapidPublicKey {
        enabled: key.is_some(),
        public_key: key,
    }))
}

/// Registra (o renueva) la suscripción push de este navegador para el usuario actual.
#[utoipa::path(post, path = "/push/subscriptions", tag = "push", request_body = SubscriptionInput,
    responses((status = 201, body = SubscriptionCreated), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn subscribe(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(input): Json<SubscriptionInput>,
) -> AppResult<(StatusCode, Json<SubscriptionCreated>)> {
    require_internal(&p)?;
    let endpoint = input.endpoint.trim().to_string();
    webpush::validate_endpoint(&endpoint)
        .map_err(|_| AppError::bad_request("endpoint de push no válido"))?;
    if input.keys.p256dh.len() > 200 || input.keys.auth.len() > 100 {
        return Err(AppError::bad_request("claves de la suscripción no válidas"));
    }
    webpush::parse_p256dh(&input.keys.p256dh)
        .and_then(|_| webpush::parse_auth(&input.keys.auth))
        .map_err(|_| AppError::bad_request("claves de la suscripción no válidas"))?;
    let user_agent = input
        .user_agent
        .map(|u| u.chars().take(USER_AGENT_MAX).collect::<String>());

    let mut tx = state.pool.begin().await?;
    let r = subscribe_in_tx(&mut tx, &p, &endpoint, &input.keys, user_agent.as_deref()).await;
    let id = finish_tx(tx, r).await?;
    Ok((StatusCode::CREATED, Json(SubscriptionCreated { id })))
}

async fn subscribe_in_tx(
    tx: &mut sqlx::PgConnection,
    p: &Principal,
    endpoint: &str,
    keys: &SubscriptionKeys,
    user_agent: Option<&str>,
) -> AppResult<String> {
    let existing: Option<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT s.id, s.user_id, u.org_id FROM push_subscriptions s
         LEFT JOIN users u ON u.id = s.user_id
         WHERE s.endpoint = $1 FOR UPDATE OF s",
    )
    .bind(endpoint)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((_, _, owner_org)) = &existing
        && owner_org.as_deref() != Some(p.org_id.as_str())
    {
        return Err(AppError::Conflict(
            "no se pudo registrar la suscripción".into(),
        ));
    }
    let id = match existing {
        Some((id, owner, _)) if owner == p.user_id => {
            sqlx::query(
                "UPDATE push_subscriptions SET p256dh = $2, auth = $3, user_agent = $4, last_seen_at = now()
                 WHERE id = $1",
            )
            .bind(&id)
            .bind(&keys.p256dh)
            .bind(&keys.auth)
            .bind(user_agent)
            .execute(&mut *tx)
            .await?;
            id
        }
        other => {
            if let Some((old_id, _, _)) = other {
                // El navegador pasó a otra persona: la suscripción anterior deja de existir.
                sqlx::query("DELETE FROM push_subscriptions WHERE id = $1")
                    .bind(&old_id)
                    .execute(&mut *tx)
                    .await?;
            }
            let id: String = sqlx::query_scalar(
                "INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth, user_agent)
                 VALUES ($1, $2, $3, $4, $5) RETURNING id",
            )
            .bind(&p.user_id)
            .bind(endpoint)
            .bind(&keys.p256dh)
            .bind(&keys.auth)
            .bind(user_agent)
            .fetch_one(&mut *tx)
            .await?;
            activity::record(
                tx,
                p,
                Entry {
                    entity_type: "push_subscription",
                    entity_id: &id,
                    action: "created",
                    before: None,
                    // Sin el endpoint ni las claves (son credenciales del navegador).
                    after: Some(json!({ "userId": p.user_id })),
                    reason: None,
                },
            )
            .await?;
            id
        }
    };
    // Límite por usuario: se descartan las más antiguas.
    sqlx::query(
        "DELETE FROM push_subscriptions WHERE user_id = $1 AND id NOT IN (
             SELECT id FROM push_subscriptions WHERE user_id = $1
             ORDER BY last_seen_at DESC, id DESC LIMIT $2)",
    )
    .bind(&p.user_id)
    .bind(MAX_SUBSCRIPTIONS_PER_USER)
    .execute(&mut *tx)
    .await?;
    Ok(id)
}

/// Elimina una suscripción propia (idempotente: 204 aunque no exista).
#[utoipa::path(delete, path = "/push/subscriptions", tag = "push", request_body = UnsubscribeInput,
    responses((status = 204), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn unsubscribe(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(input): Json<UnsubscribeInput>,
) -> AppResult<StatusCode> {
    require_internal(&p)?;
    if input.endpoint.len() > 2048 {
        return Err(AppError::bad_request("endpoint de push no válido"));
    }
    let mut tx = state.pool.begin().await?;
    let deleted: Option<String> = sqlx::query_scalar(
        "DELETE FROM push_subscriptions WHERE endpoint = $1 AND user_id = $2 RETURNING id",
    )
    .bind(input.endpoint.trim())
    .bind(&p.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = deleted {
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "push_subscription",
                entity_id: &id,
                action: "deleted",
                before: Some(json!({ "userId": p.user_id })),
                after: None,
                reason: None,
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
