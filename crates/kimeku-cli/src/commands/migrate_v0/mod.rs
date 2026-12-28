//! `kimeku migrate-from-v0`: importa los datos de una base de la v0.1.x (Next.js + Prisma)
//! a la base de la 0.2 configurada.
//!
//! - **Origen**: solo lectura (`SET TRANSACTION READ ONLY`, `REPEATABLE READ`: una foto
//!   coherente). Tablas de Prisma: `"User"`, `"Process"`, … con columnas `"camelCase"`.
//! - **Destino**: una sola transacción; `--dry-run` la deshace al final (no copia archivos).
//!   Debe estar vacío de datos de negocio. Se admite lo que deja `kimeku setup`: una
//!   organización (la que se usa) y sus usuarios; un usuario de la v0 con el mismo email que
//!   uno existente se **fusiona** con él (se conserva la cuenta existente: su contraseña y su
//!   rol) y todo lo suyo pasa a la cuenta existente. Si no hay organización se crea una.
//! - **Ids**: los ids de la 0.2 son TEXT; se conservan los cuid de la v0 (salvo los archivos,
//!   que reciben un UUIDv7 nuevo porque la v0 no los tenía como entidad).
//! - **Contraseñas** bcrypt y **API keys** `dia_…` (bcrypt) se conservan tal cual: el
//!   servidor las verifica y las migra a Argon2id/SHA-256 en el primer uso.
//! - **Secretos cifrados** `enc:v1:` (tokens OAuth, secretos de webhooks) se copian tal cual:
//!   configura `KIMEKU_LEGACY_ENCRYPTION_KEY` (la `INTEGRATIONS_ENCRYPTION_KEY` de la v0) y
//!   ejecuta `kimeku secrets reencrypt`. Los que estaban en claro se cifran con la clave activa.
//! - **Archivos**: se copian desde `--uploads-dir` (el `UPLOAD_DIR` de la v0) a
//!   `{data_dir}/files/AAAA/MM/<uuid>` con SHA-256 y tipo detectado por contenido (mismas reglas
//!   que el servidor). Los que faltan, no se permiten o son enlaces simbólicos se omiten y se
//!   reportan.
//! - **Flows**: ver [`flows`]. Los que no pasan la validación de la 0.2 se importan inactivos.
//! - No se migran: sesiones (todos vuelven a iniciar sesión), tokens de verificación, tokens
//!   de webhooks de flows (se generan nuevos) ni avatares (texto libre en la v0).

mod files;
mod flows;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use kimeku_core::crypto::Keyring;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{Connection, PgConnection, Row};

use super::{Ctx, ui};
use crate::cli::MigrateFromV0Args;

/// Filas de una tabla de origen (cada una como objeto JSON con los nombres de Prisma).
type Rows = Vec<Map<String, Value>>;

/// Resultado por entidad.
#[derive(Debug, Default, Clone, Serialize)]
pub struct EntityReport {
    /// Filas en la v0.
    pub source: usize,
    /// Filas importadas.
    pub imported: usize,
    /// Filas omitidas (con motivo en `warnings`).
    pub skipped: usize,
}

/// Informe completo (se imprime en texto o en JSON con `--json`).
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub dry_run: bool,
    pub org_id: String,
    pub org_created: bool,
    pub entities: BTreeMap<&'static str, EntityReport>,
    pub merged_users: Vec<String>,
    pub inactive_flows: Vec<String>,
    pub skipped_files: Vec<String>,
    pub warnings: Vec<String>,
    pub legacy_encrypted_values: usize,
    pub encrypted_plaintext_values: usize,
    pub files_copied: usize,
}

impl Report {
    fn entity(&mut self, name: &'static str) -> &mut EntityReport {
        self.entities.entry(name).or_default()
    }
    fn count(&mut self, name: &'static str, source: usize, imported: usize) {
        let e = self.entity(name);
        e.source += source;
        e.imported += imported;
        e.skipped += source.saturating_sub(imported);
    }
    fn warn(&mut self, msg: impl Into<String>) {
        self.warnings.push(msg.into());
    }
}

// ───────────────────────── utilidades de filas ─────────────────────────

fn get_str(m: &Map<String, Value>, k: &str) -> Option<String> {
    match m.get(k) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn req_str(m: &Map<String, Value>, k: &str) -> String {
    get_str(m, k).unwrap_or_default()
}

/// Prisma guarda `timestamp(3)` sin zona, en UTC: `row_to_json` lo da sin sufijo.
fn ts(m: &Map<String, Value>, k: &str) -> Value {
    match m.get(k) {
        Some(Value::String(s)) if !s.is_empty() => {
            let has_zone = s.ends_with('Z')
                || s.get(19..)
                    .is_some_and(|rest| rest.contains('+') || rest.contains('-'));
            Value::String(if has_zone { s.clone() } else { format!("{s}Z") })
        }
        _ => Value::Null,
    }
}

fn int(m: &Map<String, Value>, k: &str) -> i64 {
    m.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn boolean(m: &Map<String, Value>, k: &str) -> bool {
    m.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn opt(v: Option<String>) -> Value {
    v.map(Value::String).unwrap_or(Value::Null)
}

/// Orden por profundidad para insertar padres antes que hijos. Los padres inexistentes o que
/// forman un ciclo se quitan (se devuelven en `broken`). Devuelve `(índice, profundidad)`.
fn order_by_depth(items: &[(String, Option<String>)]) -> (Vec<(usize, usize)>, Vec<usize>) {
    let index: HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.as_str(), i))
        .collect();
    let mut parent: Vec<Option<usize>> = Vec::with_capacity(items.len());
    let mut broken = Vec::new();
    for (i, (_, p)) in items.iter().enumerate() {
        match p {
            None => parent.push(None),
            Some(p) => match index.get(p.as_str()) {
                Some(&j) if j != i => parent.push(Some(j)),
                _ => {
                    parent.push(None);
                    broken.push(i);
                }
            },
        }
    }
    let mut depth: Vec<Option<usize>> = vec![None; items.len()];
    for start in 0..items.len() {
        if depth[start].is_some() {
            continue;
        }
        let mut path = vec![start];
        let mut on_path: HashSet<usize> = HashSet::from([start]);
        let base = loop {
            let cur = *path.last().expect("no vacío");
            match parent[cur] {
                None => break 0,
                Some(p) => {
                    if let Some(d) = depth[p] {
                        break d + 1;
                    }
                    if on_path.contains(&p) {
                        // Ciclo: se corta el enlace del último nodo.
                        parent[cur] = None;
                        broken.push(cur);
                        break 0;
                    }
                    path.push(p);
                    on_path.insert(p);
                }
            }
        };
        for (d, &n) in (base..).zip(path.iter().rev()) {
            depth[n] = Some(d);
        }
    }
    let mut out: Vec<(usize, usize)> = depth
        .into_iter()
        .enumerate()
        .map(|(i, d)| (i, d.unwrap_or(0)))
        .collect();
    out.sort_by_key(|(i, d)| (*d, *i));
    (out, broken)
}

/// Inserta filas (objetos JSON con los nombres de columna del destino) con
/// `jsonb_to_recordset`, en lotes. `cols` = `(columna, tipo)` de una lista fija.
async fn insert_rows(
    tx: &mut PgConnection,
    table: &str,
    cols: &[(&str, &str)],
    rows: &[Value],
) -> anyhow::Result<usize> {
    if rows.is_empty() {
        return Ok(0);
    }
    let names: Vec<&str> = cols.iter().map(|c| c.0).collect();
    let defs: Vec<String> = cols.iter().map(|(n, t)| format!("{n} {t}")).collect();
    let sql = format!(
        "INSERT INTO {table} ({names}) SELECT {names} FROM jsonb_to_recordset($1) AS x({defs})",
        names = names.join(", "),
        defs = defs.join(", ")
    );
    for chunk in rows.chunks(500) {
        sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .bind(Value::Array(chunk.to_vec()))
            .execute(&mut *tx)
            .await
            .with_context(|| format!("insertando en {table}"))?;
    }
    Ok(rows.len())
}

/// Inserta por niveles de profundidad (padres antes que hijos, para los triggers de jerarquía).
async fn insert_by_depth(
    tx: &mut PgConnection,
    table: &str,
    cols: &[(&str, &str)],
    rows: Vec<(usize, Value)>,
) -> anyhow::Result<usize> {
    let mut total = 0;
    let mut level: Vec<Value> = Vec::new();
    let mut current = None;
    for (d, row) in rows {
        if current.is_some_and(|c| c != d) {
            total += insert_rows(tx, table, cols, &level).await?;
            level.clear();
        }
        current = Some(d);
        level.push(row);
    }
    total += insert_rows(tx, table, cols, &level).await?;
    Ok(total)
}

// ───────────────────────── origen ─────────────────────────

/// Tablas de la v0 que se leen (nombres de modelo de Prisma).
const SOURCE_TABLES: &[&str] = &[
    "User",
    "Account",
    "Area",
    "AreaMember",
    "OrgNode",
    "Client",
    "Tag",
    "Process",
    "ProcessArea",
    "ProcessClient",
    "ProcessTag",
    "ProcessCode",
    "ProcessVersion",
    "Attachment",
    "Bitacora",
    "BitacoraProcess",
    "BitacoraVersion",
    "Historial",
    "HistorialStep",
    "HistorialStepComment",
    "ApiKey",
    "FlowDefinition",
    "FlowExecution",
    "FlowNodeExecution",
    "Todo",
    "TodoEvent",
    "TodoTag",
    "PushSubscription",
    "RepoBinding",
];

struct Source {
    conn: PgConnection,
    present: HashSet<&'static str>,
}

impl Source {
    async fn open(url: &str) -> anyhow::Result<Self> {
        let mut conn = PgConnection::connect(url)
            .await
            .context("no se pudo conectar a la base de la v0 (--from)")?;
        // Una sola transacción de solo lectura con una foto coherente de todos los datos.
        sqlx::query("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut conn)
            .await?;
        sqlx::query("SET TRANSACTION READ ONLY")
            .execute(&mut conn)
            .await?;
        let mut present = HashSet::new();
        for t in SOURCE_TABLES {
            let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
                .bind(format!("\"{t}\""))
                .fetch_one(&mut conn)
                .await?;
            if exists {
                present.insert(*t);
            }
        }
        if !present.contains("User") || !present.contains("Process") {
            bail!(
                "la base indicada en --from no parece de Kimeku v0.1.x (faltan las tablas \"User\" y \"Process\")"
            );
        }
        Ok(Self { conn, present })
    }

    /// Todas las filas de `table` (de [`SOURCE_TABLES`]) como objetos JSON.
    async fn rows(&mut self, table: &'static str, order: &str) -> anyhow::Result<Rows> {
        if !self.present.contains(table) {
            return Ok(Vec::new());
        }
        let sql = format!("SELECT row_to_json(t)::jsonb FROM \"{table}\" t ORDER BY {order}");
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .fetch_all(&mut self.conn)
            .await
            .with_context(|| format!("leyendo \"{table}\" de la v0"))?;
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let v: Value = r.try_get(0)?;
            if let Value::Object(m) = v {
                out.push(m);
            }
        }
        Ok(out)
    }

    async fn close(mut self) {
        let _ = sqlx::query("ROLLBACK").execute(&mut self.conn).await;
        let _ = self.conn.close().await;
    }
}

// ───────────────────────── comando ─────────────────────────

/// Tablas de negocio que deben estar vacías en el destino.
const BUSINESS_TABLES: &[&str] = &[
    "clients",
    "areas",
    "org_nodes",
    "tags",
    "files",
    "processes",
    "bitacoras",
    "historiales",
    "flow_definitions",
    "todos",
    "repo_bindings",
    "api_keys",
];

pub async fn run(ctx: &Ctx, args: MigrateFromV0Args) -> anyhow::Result<()> {
    let (cfg, pool) = ctx.config_and_pool().await?;
    let pending = kimeku_core::db::pending_migrations(&pool).await?;
    if pending > 0 {
        bail!(
            "la base de la 0.2 tiene {pending} migraciones pendientes: ejecuta `kimeku db migrate`"
        );
    }
    let keyring = cfg
        .keyring()
        .context("llavero de cifrado no válido (KIMEKU_ENCRYPTION_KEYS)")?;
    let data_dir = ctx.data_dir(&cfg);
    let uploads = match &args.uploads_dir {
        Some(d) => Some(
            std::fs::canonicalize(d)
                .with_context(|| format!("--uploads-dir {} no existe", d.display()))?,
        ),
        None => None,
    };

    ui::title("Migración desde Kimeku v0.1.x");
    if args.dry_run {
        ui::info("modo --dry-run: se valida todo y se deshace al final (no se copian archivos)");
    } else {
        ui::hint("Antes de continuar haz un respaldo de la base de la 0.2: kimeku db backup");
        if !args.yes {
            if !std::io::stdin().is_terminal() {
                bail!("sin terminal para confirmar: usa --yes (o prueba antes con --dry-run)");
            }
            let go = dialoguer::Confirm::new()
                .with_prompt("¿Importar los datos de la v0 en esta instalación?")
                .default(false)
                .interact()?;
            if !go {
                bail!("cancelado");
            }
        }
    }

    let mut src = Source::open(&args.from).await?;
    let mut copied: Vec<PathBuf> = Vec::new();
    let mut conn = pool.acquire().await?;
    let mut tx = conn.begin().await?;
    let result = migrate(
        &mut src,
        &mut tx,
        &keyring,
        &args,
        &data_dir,
        uploads.as_deref(),
        cfg.max_upload_mb.saturating_mul(1024 * 1024),
        &mut copied,
    )
    .await;
    src.close().await;
    let report = match result {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.rollback().await;
            remove_copied(&copied);
            return Err(e.context("la migración se deshizo (no se cambió nada)"));
        }
    };
    if args.dry_run {
        tx.rollback().await?;
    } else if let Err(e) = tx.commit().await {
        remove_copied(&copied);
        return Err(anyhow::Error::from(e).context("no se pudo confirmar la migración"));
    }
    print_report(ctx, &report)?;
    Ok(())
}

fn remove_copied(copied: &[PathBuf]) {
    for p in copied {
        let _ = std::fs::remove_file(p);
    }
}

fn print_report(ctx: &Ctx, r: &Report) -> anyhow::Result<()> {
    if ctx.json {
        return ui::print_json(r);
    }
    ui::section("Resultado");
    for (name, e) in &r.entities {
        let line = format!(
            "{name}: {} importados de {}{}",
            e.imported,
            e.source,
            if e.skipped > 0 {
                format!(" ({} omitidos)", e.skipped)
            } else {
                String::new()
            }
        );
        if e.skipped > 0 {
            ui::warn(line);
        } else {
            ui::ok(line);
        }
    }
    if r.files_copied > 0 {
        ui::ok(format!("archivos copiados: {}", r.files_copied));
    }
    for u in &r.merged_users {
        ui::info(format!("usuario fusionado con la cuenta existente: {u}"));
    }
    for f in &r.inactive_flows {
        ui::warn(format!("flow importado INACTIVO (revisar): {f}"));
    }
    for f in &r.skipped_files {
        ui::warn(format!("archivo omitido: {f}"));
    }
    for w in &r.warnings {
        ui::warn(w);
    }
    ui::section("Siguientes pasos");
    if r.legacy_encrypted_values > 0 {
        ui::hint(format!(
            "{} valores cifrados con la clave de la v0 (enc:v1): pon la INTEGRATIONS_ENCRYPTION_KEY de la v0 en \
             KIMEKU_LEGACY_ENCRYPTION_KEY (secrets.env) y ejecuta: kimeku secrets reencrypt",
            r.legacy_encrypted_values
        ));
    }
    ui::hint(
        "Las sesiones de la v0 no se migran: cada persona vuelve a iniciar sesión con su contraseña de siempre.",
    );
    ui::hint(
        "Los tokens de webhooks de flows no se migran: genera uno nuevo en cada flow que lo use.",
    );
    if r.dry_run {
        ui::info("--dry-run: no se guardó nada. Ejecuta de nuevo sin --dry-run para importar.");
    } else {
        ui::ok("migración completada");
    }
    Ok(())
}

/// Cifra en la 0.2 un secreto de la v0: `enc:*` se conserva; el texto en claro se cifra.
fn seal(keyring: &Keyring, report: &mut Report, v: Option<String>) -> anyhow::Result<Value> {
    match v {
        None => Ok(Value::Null),
        Some(s) if s.is_empty() => Ok(Value::Null),
        Some(s) if Keyring::is_encrypted(&s) => {
            if s.starts_with("enc:v1:") {
                report.legacy_encrypted_values += 1;
            }
            Ok(Value::String(s))
        }
        Some(s) => {
            report.encrypted_plaintext_values += 1;
            Ok(Value::String(
                keyring
                    .encrypt(&s)
                    .context("cifrando un secreto de la v0")?,
            ))
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn migrate(
    src: &mut Source,
    tx: &mut PgConnection,
    keyring: &Keyring,
    args: &MigrateFromV0Args,
    data_dir: &Path,
    uploads: Option<&Path>,
    max_bytes: u64,
    copied: &mut Vec<PathBuf>,
) -> anyhow::Result<Report> {
    let mut report = Report {
        dry_run: args.dry_run,
        ..Default::default()
    };
    // Una migración a la vez.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('kimeku:migrate-from-v0', 0))")
        .execute(&mut *tx)
        .await?;

    // ── Destino vacío ──
    for t in BUSINESS_TABLES {
        let any: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM {t})"
        )))
        .fetch_one(&mut *tx)
        .await?;
        if any {
            bail!(
                "la base de la 0.2 ya tiene datos ({t}): migrate-from-v0 solo importa en una instalación \
                 recién creada (solo la organización y los usuarios de `kimeku setup`)"
            );
        }
    }
    let orgs: Vec<(String,)> = sqlx::query_as("SELECT id FROM organizations ORDER BY created_at")
        .fetch_all(&mut *tx)
        .await?;
    let org_id = match orgs.len() {
        0 => {
            let name = args
                .org_name
                .clone()
                .unwrap_or_else(|| "Mi organización".into());
            let name = name.trim().to_owned();
            if name.is_empty() || name.chars().count() > 200 {
                bail!("nombre de organización inválido (1 a 200 caracteres)");
            }
            report.org_created = true;
            sqlx::query_scalar(
                "INSERT INTO organizations (name, slug) VALUES ($1, $2) RETURNING id",
            )
            .bind(&name)
            .bind(super::setup::slugify(&name))
            .fetch_one(&mut *tx)
            .await?
        }
        1 => orgs[0].0.clone(),
        _ => bail!("hay varias organizaciones: migrate-from-v0 solo admite una"),
    };
    report.org_id = org_id.clone();
    let org = Value::String(org_id.clone());

    // ── Clientes ──
    let rows = src.rows("Client", "\"createdAt\", id").await?;
    let mut clients = HashSet::new();
    let out: Vec<Value> = rows
        .iter()
        .map(|r| {
            clients.insert(req_str(r, "id"));
            json!({
                "id": req_str(r, "id"), "org_id": org, "name": req_str(r, "name"),
                "description": opt(get_str(r, "description")),
                "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "clients",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("name", "text"),
            ("description", "text"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("clients", rows.len(), n);

    // ── Usuarios ──
    let existing: Vec<(String, String)> =
        sqlx::query_as("SELECT id, lower(email::text) FROM users WHERE org_id = $1")
            .bind(&org_id)
            .fetch_all(&mut *tx)
            .await?;
    let mut by_email: HashMap<String, String> = existing.into_iter().map(|(i, e)| (e, i)).collect();
    let mut users: HashMap<String, String> = HashMap::new(); // id v0 → id destino
    let rows = src.rows("User", "\"createdAt\", id").await?;
    let mut out = Vec::new();
    let mut avatars = 0;
    for r in &rows {
        let id = req_str(r, "id");
        let email = req_str(r, "email").trim().to_owned();
        let key = email.to_lowercase();
        if let Some(target) = by_email.get(&key) {
            users.insert(id, target.clone());
            report.merged_users.push(email);
            continue;
        }
        let mut role = req_str(r, "role");
        if !matches!(role.as_str(), "ADMIN" | "EDITOR" | "VIEWER" | "CLIENT") {
            role = "VIEWER".into();
        }
        let mut client_id = get_str(r, "clientId").filter(|c| clients.contains(c));
        let mut disabled = Value::Null;
        if role == "CLIENT" && client_id.is_none() {
            report.warn(format!(
                "usuario {email}: rol CLIENT sin cliente; se importa como VIEWER deshabilitado"
            ));
            role = "VIEWER".into();
            disabled = Value::String(jiff::Timestamp::now().to_string());
        } else if role != "CLIENT" && client_id.is_some() {
            report.warn(format!(
                "usuario {email}: rol {role} con cliente asignado; se quita el cliente"
            ));
            client_id = None;
        }
        if get_str(r, "avatar").is_some_and(|a| !a.is_empty()) {
            avatars += 1;
        }
        let password = get_str(r, "password").filter(|p| !p.is_empty());
        users.insert(id.clone(), id.clone());
        by_email.insert(key, id.clone());
        out.push(json!({
            "id": id, "org_id": org, "name": req_str(r, "name"), "email": email,
            "password_hash": opt(password), "role": role, "client_id": opt(client_id),
            "disabled_at": disabled,
            "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
        }));
    }
    if avatars > 0 {
        report.warn(format!(
            "{avatars} avatares de la v0 no se migran (eran texto libre); cada persona puede subir el suyo"
        ));
    }
    let n = insert_rows(
        tx,
        "users",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("name", "text"),
            ("email", "citext"),
            ("password_hash", "text"),
            ("role", "text"),
            ("client_id", "text"),
            ("disabled_at", "timestamptz"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("users", rows.len(), n + report.merged_users.len());
    let user = |id: Option<String>| -> Value { opt(id.and_then(|i| users.get(&i).cloned())) };

    // ── Cuentas OAuth ──
    let rows = src.rows("Account", "id").await?;
    let mut out = Vec::new();
    for r in &rows {
        let provider = req_str(r, "provider").to_lowercase();
        let uid = user(get_str(r, "userId"));
        if !matches!(provider.as_str(), "github" | "gitlab") || uid.is_null() {
            report.warn(format!(
                "cuenta OAuth {} ({provider}) omitida: proveedor no soportado o sin usuario",
                req_str(r, "id")
            ));
            continue;
        }
        let expires = r
            .get("expires_at")
            .and_then(Value::as_i64)
            .and_then(|s| jiff::Timestamp::from_second(s).ok())
            .map(|t| Value::String(t.to_string()))
            .unwrap_or(Value::Null);
        out.push(json!({
            "id": req_str(r, "id"), "user_id": uid, "provider": provider,
            "provider_account_id": req_str(r, "providerAccountId"),
            "access_token_enc": seal(keyring, &mut report, get_str(r, "access_token"))?,
            "refresh_token_enc": seal(keyring, &mut report, get_str(r, "refresh_token"))?,
            "expires_at": expires, "scope": opt(get_str(r, "scope")),
        }));
    }
    let n = insert_rows(
        tx,
        "oauth_accounts",
        &[
            ("id", "text"),
            ("user_id", "text"),
            ("provider", "text"),
            ("provider_account_id", "text"),
            ("access_token_enc", "text"),
            ("refresh_token_enc", "text"),
            ("expires_at", "timestamptz"),
            ("scope", "text"),
        ],
        &out,
    )
    .await?;
    report.count("oauth_accounts", rows.len(), n);

    // ── API keys (bcrypt de la v0; el servidor las migra a SHA-256 en el primer uso) ──
    let rows = src.rows("ApiKey", "\"createdAt\", id").await?;
    let mut out = Vec::new();
    for r in &rows {
        let uid = user(get_str(r, "userId"));
        let hash = req_str(r, "hashedKey");
        if uid.is_null() || !hash.starts_with("$2") {
            report.warn(format!(
                "API key {} omitida: sin usuario o con un hash que no es bcrypt",
                req_str(r, "prefix")
            ));
            continue;
        }
        let scopes: Vec<String> = r
            .get("scopes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let valid: Vec<String> = scopes
            .iter()
            .filter(|s| kimeku_authz::Scope::parse(s).is_some())
            .cloned()
            .collect();
        if valid.len() != scopes.len() {
            report.warn(format!(
                "API key {}: se quitaron scopes desconocidos",
                req_str(r, "prefix")
            ));
        }
        out.push(json!({
            "id": req_str(r, "id"), "org_id": org, "user_id": uid, "name": req_str(r, "name"),
            "prefix": req_str(r, "prefix"), "hash_algo": "bcrypt", "key_hash": hash,
            "scopes": valid, "created_by": uid,
            "last_used_at": ts(r, "lastUsedAt"), "expires_at": ts(r, "expiresAt"),
            "revoked_at": ts(r, "revokedAt"), "created_at": ts(r, "createdAt"),
        }));
    }
    let n = insert_rows(
        tx,
        "api_keys",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("user_id", "text"),
            ("name", "text"),
            ("prefix", "text"),
            ("hash_algo", "text"),
            ("key_hash", "text"),
            ("scopes", "text[]"),
            ("created_by", "text"),
            ("last_used_at", "timestamptz"),
            ("expires_at", "timestamptz"),
            ("revoked_at", "timestamptz"),
            ("created_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("api_keys", rows.len(), n);

    // ── Suscripciones push ──
    let rows = src.rows("PushSubscription", "\"createdAt\", id").await?;
    let out: Vec<Value> = rows
        .iter()
        .filter_map(|r| {
            let uid = user(get_str(r, "userId"));
            (!uid.is_null()).then(|| {
                json!({
                    "id": req_str(r, "id"), "user_id": uid, "endpoint": req_str(r, "endpoint"),
                    "p256dh": req_str(r, "p256dh"), "auth": req_str(r, "auth"),
                    "user_agent": opt(get_str(r, "userAgent")),
                    "created_at": ts(r, "createdAt"), "last_seen_at": ts(r, "lastSeen"),
                })
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "push_subscriptions",
        &[
            ("id", "text"),
            ("user_id", "text"),
            ("endpoint", "text"),
            ("p256dh", "text"),
            ("auth", "text"),
            ("user_agent", "text"),
            ("created_at", "timestamptz"),
            ("last_seen_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("push_subscriptions", rows.len(), n);

    // ── Áreas y miembros ──
    let rows = src.rows("Area", "\"createdAt\", id").await?;
    let mut areas = HashSet::new();
    let out: Vec<Value> = rows
        .iter()
        .map(|r| {
            areas.insert(req_str(r, "id"));
            json!({
                "id": req_str(r, "id"), "org_id": org, "name": req_str(r, "name"),
                "description": opt(get_str(r, "description")),
                "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "areas",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("name", "text"),
            ("description", "text"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("areas", rows.len(), n);

    let rows = src.rows("AreaMember", "\"areaId\", \"userId\"").await?;
    let mut seen = HashSet::new();
    let out: Vec<Value> = rows
        .iter()
        .filter_map(|r| {
            let a = req_str(r, "areaId");
            let u = user(get_str(r, "userId"));
            let ok = areas.contains(&a) && !u.is_null() && seen.insert((a.clone(), u.to_string()));
            ok.then(|| json!({ "area_id": a, "user_id": u, "created_at": ts(r, "createdAt") }))
        })
        .collect();
    let n = insert_rows(
        tx,
        "area_members",
        &[
            ("area_id", "text"),
            ("user_id", "text"),
            ("created_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("area_members", rows.len(), n);

    // ── Organigrama (jerarquía + orden) ──
    let rows = src.rows("OrgNode", "\"order\", \"createdAt\", id").await?;
    let tree: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|r| (req_str(r, "id"), get_str(r, "parentId")))
        .collect();
    let (order, broken) = order_by_depth(&tree);
    for &i in &broken {
        report.warn(format!(
            "organigrama: el nodo {} tenía un padre inexistente o un ciclo; queda en la raíz",
            tree[i].0
        ));
    }
    let broken: HashSet<usize> = broken.into_iter().collect();
    let mut used_users = HashSet::new();
    let out: Vec<(usize, Value)> = order
        .iter()
        .map(|&(i, d)| {
            let r = &rows[i];
            let mut uid = user(get_str(r, "userId"));
            if !uid.is_null() && !used_users.insert(uid.to_string()) {
                uid = Value::Null; // un usuario fusionado podría repetirse
            }
            (
                d,
                json!({
                    "id": tree[i].0, "org_id": org, "name": req_str(r, "name"),
                    "title": opt(get_str(r, "title")),
                    "parent_id": if broken.contains(&i) { Value::Null } else { opt(tree[i].1.clone()) },
                    "user_id": uid, "position": int(r, "order"),
                    "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
                }),
            )
        })
        .collect();
    let n = insert_by_depth(
        tx,
        "org_nodes",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("name", "text"),
            ("title", "text"),
            ("parent_id", "text"),
            ("user_id", "text"),
            ("position", "integer"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        out,
    )
    .await?;
    report.count("org_nodes", rows.len(), n);

    // ── Etiquetas ──
    let rows = src.rows("Tag", "id").await?;
    let mut tags = HashSet::new();
    let out: Vec<Value> = rows
        .iter()
        .map(|r| {
            tags.insert(req_str(r, "id"));
            let color = get_str(r, "color")
                .filter(|c| {
                    c.len() == 7
                        && c.starts_with('#')
                        && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
                })
                .unwrap_or_else(|| "#c2664a".into());
            json!({ "id": req_str(r, "id"), "org_id": org, "name": req_str(r, "name"), "color": color })
        })
        .collect();
    let n = insert_rows(
        tx,
        "tags",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("name", "text"),
            ("color", "text"),
        ],
        &out,
    )
    .await?;
    report.count("tags", rows.len(), n);

    // ── Procesos (jerarquía + orden) ──
    let rows = src.rows("Process", "\"order\", \"createdAt\", id").await?;
    let tree: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|r| (req_str(r, "id"), get_str(r, "parentId")))
        .collect();
    let (order, broken) = order_by_depth(&tree);
    for &i in &broken {
        report.warn(format!(
            "proceso {}: tenía un padre inexistente o un ciclo; queda en la raíz",
            tree[i].0
        ));
    }
    let broken: HashSet<usize> = broken.into_iter().collect();
    let processes: HashSet<String> = tree.iter().map(|(id, _)| id.clone()).collect();
    let process_pos: HashMap<String, i64> = rows
        .iter()
        .map(|r| (req_str(r, "id"), int(r, "order")))
        .collect();
    let out: Vec<(usize, Value)> = order
        .iter()
        .map(|&(i, d)| {
            let r = &rows[i];
            (
                d,
                json!({
                    "id": tree[i].0, "org_id": org, "title": req_str(r, "title"),
                    "description": opt(get_str(r, "description")),
                    "parent_id": if broken.contains(&i) { Value::Null } else { opt(tree[i].1.clone()) },
                    "position": int(r, "order"), "version": int(r, "version").max(1),
                    "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
                }),
            )
        })
        .collect();
    let n = insert_by_depth(
        tx,
        "processes",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("title", "text"),
            ("description", "text"),
            ("parent_id", "text"),
            ("position", "integer"),
            ("version", "integer"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        out,
    )
    .await?;
    report.count("processes", rows.len(), n);

    for (table, src_table, col, set, target, name) in [
        (
            "process_areas",
            "ProcessArea",
            "areaId",
            &areas,
            "area_id",
            "process_areas",
        ),
        (
            "process_clients",
            "ProcessClient",
            "clientId",
            &clients,
            "client_id",
            "process_clients",
        ),
        (
            "process_tags",
            "ProcessTag",
            "tagId",
            &tags,
            "tag_id",
            "process_tags",
        ),
    ] {
        let rows = src
            .rows(src_table, &format!("\"processId\", \"{col}\""))
            .await?;
        let out: Vec<Value> = rows
            .iter()
            .filter(|r| {
                processes.contains(&req_str(r, "processId")) && set.contains(&req_str(r, col))
            })
            .map(|r| {
                let mut m = Map::new();
                m.insert("process_id".into(), Value::String(req_str(r, "processId")));
                m.insert(target.into(), Value::String(req_str(r, col)));
                Value::Object(m)
            })
            .collect();
        let n = insert_rows(tx, table, &[("process_id", "text"), (target, "text")], &out).await?;
        report.count(name, rows.len(), n);
    }

    let rows = src
        .rows("ProcessCode", "\"processId\", \"order\", id")
        .await?;
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| processes.contains(&req_str(r, "processId")))
        .map(|r| {
            json!({
                "id": req_str(r, "id"), "process_id": req_str(r, "processId"),
                "language": req_str(r, "language"), "path": opt(get_str(r, "path")),
                "cached_code": req_str(r, "code"), "last_sha": opt(get_str(r, "lastSha")),
                "last_commit_sha": opt(get_str(r, "lastCommitSha")),
                "description": opt(get_str(r, "description")), "position": int(r, "order"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "process_code_blocks",
        &[
            ("id", "text"),
            ("process_id", "text"),
            ("language", "text"),
            ("path", "text"),
            ("cached_code", "text"),
            ("last_sha", "text"),
            ("last_commit_sha", "text"),
            ("description", "text"),
            ("position", "integer"),
        ],
        &out,
    )
    .await?;
    report.count("process_code_blocks", rows.len(), n);

    // ── Repositorios vinculados ──
    let rows = src.rows("RepoBinding", "\"createdAt\", id").await?;
    let mut out = Vec::new();
    for r in rows
        .iter()
        .filter(|r| processes.contains(&req_str(r, "processId")))
    {
        out.push(json!({
            "id": req_str(r, "id"), "process_id": req_str(r, "processId"),
            "provider": req_str(r, "provider").to_lowercase(), "base_url": opt(get_str(r, "baseUrl")),
            "repo_full_name": req_str(r, "repoFullName"),
            "default_branch": get_str(r, "defaultBranch").unwrap_or_else(|| "main".into()),
            "base_path": req_str(r, "basePath"), "webhook_id": opt(get_str(r, "webhookId")),
            "webhook_secret_enc": seal(keyring, &mut report, get_str(r, "webhookSecret"))?,
            "webhook_active": boolean(r, "webhookActive"),
            "created_by": user(get_str(r, "createdById")),
            "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
        }));
    }
    let n = insert_rows(
        tx,
        "repo_bindings",
        &[
            ("id", "text"),
            ("process_id", "text"),
            ("provider", "text"),
            ("base_url", "text"),
            ("repo_full_name", "text"),
            ("default_branch", "text"),
            ("base_path", "text"),
            ("webhook_id", "text"),
            ("webhook_secret_enc", "text"),
            ("webhook_active", "boolean"),
            ("created_by", "text"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("repo_bindings", rows.len(), n);
    if out
        .iter()
        .any(|b| b["webhook_active"].as_bool() == Some(true))
    {
        report.warn(
            "repositorios con webhook activo: comprueba en GitHub/GitLab que el webhook apunte a la URL pública de la 0.2",
        );
    }

    // ── Bitácora ──
    let rows = src.rows("Bitacora", "\"createdAt\", id").await?;
    let mut bitacoras: HashMap<String, Value> = HashMap::new(); // id → autor
    let out: Vec<Value> = rows
        .iter()
        .map(|r| {
            let author = user(get_str(r, "userId"));
            bitacoras.insert(req_str(r, "id"), author.clone());
            json!({
                "id": req_str(r, "id"), "org_id": org, "title": req_str(r, "title"),
                "description": opt(get_str(r, "description")), "version": int(r, "version").max(1),
                "author_id": author,
                "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "bitacoras",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("title", "text"),
            ("description", "text"),
            ("version", "integer"),
            ("author_id", "text"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("bitacoras", rows.len(), n);

    let rows = src
        .rows("BitacoraProcess", "\"bitacoraId\", \"processId\"")
        .await?;
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| {
            bitacoras.contains_key(&req_str(r, "bitacoraId"))
                && processes.contains(&req_str(r, "processId"))
        })
        .map(|r| json!({ "bitacora_id": req_str(r, "bitacoraId"), "process_id": req_str(r, "processId") }))
        .collect();
    let n = insert_rows(
        tx,
        "bitacora_processes",
        &[("bitacora_id", "text"), ("process_id", "text")],
        &out,
    )
    .await?;
    report.count("bitacora_processes", rows.len(), n);

    // ── Historial ──
    let rows = src.rows("Historial", "\"createdAt\", id").await?;
    let mut historiales = HashSet::new();
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| processes.contains(&req_str(r, "processId")))
        .map(|r| {
            historiales.insert(req_str(r, "id"));
            json!({
                "id": req_str(r, "id"), "org_id": org, "title": req_str(r, "title"),
                "process_id": req_str(r, "processId"), "owner_id": user(get_str(r, "userId")),
                "status": req_str(r, "status"), "notes": opt(get_str(r, "notes")),
                "started_at": ts(r, "startedAt"), "finished_at": ts(r, "finishedAt"),
                "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "historiales",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("title", "text"),
            ("process_id", "text"),
            ("owner_id", "text"),
            ("status", "text"),
            ("notes", "text"),
            ("started_at", "timestamptz"),
            ("finished_at", "timestamptz"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("historiales", rows.len(), n);

    let rows = src
        .rows("HistorialStep", "\"historialId\", \"order\", id")
        .await?;
    let mut steps = HashSet::new();
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| {
            historiales.contains(&req_str(r, "historialId"))
                && processes.contains(&req_str(r, "processId"))
        })
        .map(|r| {
            steps.insert(req_str(r, "id"));
            json!({
                "id": req_str(r, "id"), "historial_id": req_str(r, "historialId"),
                "process_id": req_str(r, "processId"), "position": int(r, "order"),
                "status": req_str(r, "status"), "notes": opt(get_str(r, "notes")),
                "started_at": ts(r, "startedAt"), "finished_at": ts(r, "finishedAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "historial_steps",
        &[
            ("id", "text"),
            ("historial_id", "text"),
            ("process_id", "text"),
            ("position", "integer"),
            ("status", "text"),
            ("notes", "text"),
            ("started_at", "timestamptz"),
            ("finished_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("historial_steps", rows.len(), n);

    let rows = src
        .rows("HistorialStepComment", "\"createdAt\", id")
        .await?;
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| steps.contains(&req_str(r, "stepId")))
        .map(|r| {
            json!({
                "id": req_str(r, "id"), "step_id": req_str(r, "stepId"),
                "author_id": user(get_str(r, "userId")), "content": req_str(r, "content"),
                "created_at": ts(r, "createdAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "historial_step_comments",
        &[
            ("id", "text"),
            ("step_id", "text"),
            ("author_id", "text"),
            ("content", "text"),
            ("created_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("historial_step_comments", rows.len(), n);

    // ── Archivos adjuntos ──
    let rows = src.rows("Attachment", "\"createdAt\", id").await?;
    let mut file_of_attachment: HashMap<String, (String, String, &'static str, u64)> =
        HashMap::new(); // id adjunto v0 → (file_id, nombre, mime, tamaño)
    let mut files_out = Vec::new();
    let mut att_out = Vec::new();
    if uploads.is_none() && !rows.is_empty() {
        report.warn(format!(
            "{} adjuntos sin importar: indica --uploads-dir con el UPLOAD_DIR de la v0",
            rows.len()
        ));
    }
    for r in &rows {
        let Some(root) = uploads else { break };
        let att_id = req_str(r, "id");
        let v0_path = req_str(r, "path");
        let parent = [
            (
                "process_id",
                get_str(r, "processId").filter(|p| processes.contains(p)),
            ),
            (
                "bitacora_id",
                get_str(r, "bitacoraId").filter(|b| bitacoras.contains_key(b)),
            ),
            (
                "historial_step_id",
                get_str(r, "historialStepId").filter(|s| steps.contains(s)),
            ),
        ]
        .into_iter()
        .find_map(|(col, v)| v.map(|v| (col, v)));
        let Some((parent_col, parent_id)) = parent else {
            report.skipped_files.push(format!(
                "{v0_path}: el adjunto no pertenece a ningún recurso importado"
            ));
            continue;
        };
        let name = kimeku_server::domain::files::sanitize_name(&req_str(r, "filename"));
        let created = ts(r, "createdAt");
        let (year, month) = created
            .as_str()
            .and_then(|s| Some((s.get(0..4)?.to_owned(), s.get(5..7)?.to_owned())))
            .filter(|(y, m)| {
                y.bytes().all(|b| b.is_ascii_digit()) && m.bytes().all(|b| b.is_ascii_digit())
            })
            .unwrap_or_else(|| ("1970".into(), "01".into()));
        let file_id = kimeku_core::ids::new_id();
        let storage_key = format!("{year}/{month}/{}", kimeku_core::ids::new_id());
        debug_assert!(kimeku_server::domain::files::valid_storage_key(
            &storage_key
        ));
        let dest = kimeku_server::domain::files::files_root(data_dir).join(&storage_key);
        let copy_to = (!args.dry_run).then_some(dest.as_path());
        let inspected = {
            let root = root.to_path_buf();
            let v0_path = v0_path.clone();
            let name = name.clone();
            let copy_to = copy_to.map(Path::to_path_buf);
            tokio::task::spawn_blocking(move || {
                files::inspect(&root, &v0_path, &name, max_bytes, copy_to.as_deref())
            })
            .await?
        };
        let info = match inspected {
            Ok(i) => i,
            Err(skip) => {
                report.skipped_files.push(format!("{v0_path}: {skip}"));
                continue;
            }
        };
        if !args.dry_run {
            copied.push(dest.clone());
            report.files_copied += 1;
        }
        file_of_attachment.insert(
            att_id.clone(),
            (file_id.clone(), name.clone(), info.mime, info.size),
        );
        files_out.push(json!({
            "id": file_id, "org_id": org, "storage_key": storage_key, "original_name": name,
            "mime_type": info.mime, "size_bytes": info.size,
            "sha256": format!("\\x{}", hex::encode(info.sha256)), "status": "attached",
            "created_at": created, "attached_at": created,
        }));
        let mut att = Map::new();
        att.insert("id".into(), Value::String(att_id));
        att.insert("file_id".into(), Value::String(file_id));
        att.insert(parent_col.into(), Value::String(parent_id));
        att.insert("created_at".into(), created);
        att_out.push(Value::Object(att));
    }
    insert_rows(
        tx,
        "files",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("storage_key", "text"),
            ("original_name", "text"),
            ("mime_type", "text"),
            ("size_bytes", "bigint"),
            ("sha256", "bytea"),
            ("status", "text"),
            ("created_at", "timestamptz"),
            ("attached_at", "timestamptz"),
        ],
        &files_out,
    )
    .await?;
    let n = insert_rows(
        tx,
        "attachments",
        &[
            ("id", "text"),
            ("file_id", "text"),
            ("process_id", "text"),
            ("bitacora_id", "text"),
            ("historial_step_id", "text"),
            ("created_at", "timestamptz"),
        ],
        &att_out,
    )
    .await?;
    report.count("attachments", rows.len(), n);

    // ── Versiones de procesos (al formato de instantánea de la 0.2) ──
    let rows = src.rows("ProcessVersion", "\"processId\", version").await?;
    let ids_of = |data: &Map<String, Value>, key: &str, field: &str| -> Vec<String> {
        let mut v: Vec<String> = data
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|x| x.get(field).and_then(Value::as_str).map(str::to_owned))
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let att_files = |data: &Map<String, Value>| -> Vec<String> {
        data.get("attachments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|a| a.get("id").and_then(Value::as_str))
            .filter_map(|id| file_of_attachment.get(id).map(|f| f.0.clone()))
            .collect()
    };
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| processes.contains(&req_str(r, "processId")))
        .map(|r| {
            let pid = req_str(r, "processId");
            let empty = Map::new();
            let data = r.get("data").and_then(Value::as_object).unwrap_or(&empty);
            let code_blocks: Vec<Value> = data
                .get("codeBlocks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(i, c)| {
                    let c = c.as_object().cloned().unwrap_or_default();
                    json!({
                        "id": get_str(&c, "id").unwrap_or_else(|| format!("v0-{i}")),
                        "language": req_str(&c, "language"),
                        "path": opt(get_str(&c, "path")),
                        "code": get_str(&c, "cachedCode").or_else(|| get_str(&c, "code")).unwrap_or_default(),
                        "description": opt(get_str(&c, "description")),
                        "position": c.get("order").and_then(Value::as_i64).unwrap_or(i as i64),
                    })
                })
                .collect();
            let snapshot = json!({
                "title": req_str(data, "title"),
                "description": opt(get_str(data, "description")),
                "steps": [],
                "parentId": opt(get_str(data, "parentId")),
                "position": process_pos.get(&pid).copied().unwrap_or(0),
                "areaIds": ids_of(data, "areas", "areaId"),
                "clientIds": ids_of(data, "clients", "clientId"),
                "tagIds": ids_of(data, "tags", "tagId"),
                "codeBlocks": code_blocks,
                "attachmentFileIds": att_files(data),
            });
            json!({
                "id": req_str(r, "id"), "process_id": pid, "version": int(r, "version"),
                "data": snapshot, "note": opt(get_str(r, "note")),
                "edited_by": user(get_str(r, "editedById")), "created_at": ts(r, "createdAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "process_versions",
        &[
            ("id", "text"),
            ("process_id", "text"),
            ("version", "integer"),
            ("data", "jsonb"),
            ("note", "text"),
            ("edited_by", "text"),
            ("created_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("process_versions", rows.len(), n);

    let rows = src
        .rows("BitacoraVersion", "\"bitacoraId\", version")
        .await?;
    let out: Vec<Value> = rows
        .iter()
        .filter_map(|r| {
            let bid = req_str(r, "bitacoraId");
            let author = bitacoras.get(&bid)?.clone();
            let empty = Map::new();
            let data = r.get("data").and_then(Value::as_object).unwrap_or(&empty);
            let attachments: Vec<Value> = data
                .get("attachments")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|a| {
                    let a = a.as_object()?;
                    let f = file_of_attachment.get(&req_str(a, "id"));
                    Some(json!({
                        "fileId": opt(f.map(|f| f.0.clone())),
                        "originalName": f.map(|f| f.1.clone()).unwrap_or_else(|| req_str(a, "filename")),
                        "mimeType": f.map(|f| f.2.to_owned()).unwrap_or_else(|| req_str(a, "mimeType")),
                        "sizeBytes": f.map(|f| f.3 as i64).unwrap_or_else(|| int(a, "size")),
                    }))
                })
                .collect();
            let snapshot = json!({
                "title": req_str(data, "title"),
                "description": opt(get_str(data, "description")),
                "version": int(r, "version"),
                "authorId": author,
                "processIds": ids_of(data, "processes", "processId"),
                "attachments": attachments,
            });
            Some(json!({
                "id": req_str(r, "id"), "bitacora_id": bid, "version": int(r, "version"),
                "data": snapshot, "note": opt(get_str(r, "note")), "created_at": ts(r, "createdAt"),
            }))
        })
        .collect();
    let n = insert_rows(
        tx,
        "bitacora_versions",
        &[
            ("id", "text"),
            ("bitacora_id", "text"),
            ("version", "integer"),
            ("data", "jsonb"),
            ("note", "text"),
            ("created_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("bitacora_versions", rows.len(), n);

    // ── Flows ──
    let rows = src.rows("FlowDefinition", "\"createdAt\", id").await?;
    let mut flow_versions: HashMap<String, i64> = HashMap::new();
    let mut out = Vec::new();
    for r in rows
        .iter()
        .filter(|r| processes.contains(&req_str(r, "processId")))
    {
        let id = req_str(r, "id");
        let name: String = req_str(r, "name").chars().take(200).collect();
        let null = Value::Null;
        let conv = flows::convert(
            r.get("nodes").unwrap_or(&null),
            r.get("edges").unwrap_or(&null),
            r.get("triggers").unwrap_or(&null),
        );
        for note in &conv.notes {
            report.warn(format!("flow «{name}» ({id}): {note}"));
        }
        let (nodes, edges, triggers, active) = match kimeku_server::domain::flows::graph::parse(
            &conv.nodes,
            &conv.edges,
            &conv.triggers,
        ) {
            Ok(mut g) => {
                kimeku_server::domain::flows::secrets::seal_plain(keyring, &mut g)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                (
                    g.nodes_json(),
                    g.edges_json(),
                    g.triggers_json(),
                    boolean(r, "active"),
                )
            }
            Err(e) => {
                report.inactive_flows.push(format!("«{name}» ({id}): {e}"));
                let nodes =
                    kimeku_server::domain::flows::secrets::seal_plain_json(keyring, &conv.nodes)
                        .map_err(|e| anyhow::anyhow!("{e}"))?;
                (nodes, conv.edges, conv.triggers, false)
            }
        };
        let version = int(r, "version").max(1);
        flow_versions.insert(id.clone(), version);
        out.push(json!({
            "id": id, "org_id": org, "process_id": req_str(r, "processId"), "name": name,
            "version": version, "nodes": nodes, "edges": edges, "triggers": triggers,
            "active": active, "version_note": "Importado desde Kimeku v0.1.x",
            "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
        }));
    }
    let n = insert_rows(
        tx,
        "flow_definitions",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("process_id", "text"),
            ("name", "text"),
            ("version", "integer"),
            ("nodes", "jsonb"),
            ("edges", "jsonb"),
            ("triggers", "jsonb"),
            ("active", "boolean"),
            ("version_note", "text"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("flow_definitions", rows.len(), n);

    // Ejecuciones: la v0 no tenía motor (solo quedaban PENDING). Las no terminadas se
    // cancelan para que el motor de la 0.2 no las ejecute.
    let rows = src.rows("FlowExecution", "\"createdAt\", id").await?;
    let mut executions = HashSet::new();
    let mut cancelled = 0;
    let out: Vec<Value> = rows
        .iter()
        .filter_map(|r| {
            let fid = req_str(r, "flowDefinitionId");
            let version = *flow_versions.get(&fid)?;
            let mut status = req_str(r, "status");
            let mut error = get_str(r, "error");
            if matches!(status.as_str(), "PENDING" | "RUNNING") {
                status = "CANCELLED".into();
                error =
                    Some("cancelada al migrar desde la v0 (no tenía motor de ejecución)".into());
                cancelled += 1;
            }
            executions.insert(req_str(r, "id"));
            Some(json!({
                "id": req_str(r, "id"), "org_id": org, "flow_id": fid, "flow_version": version,
                "status": status, "triggered_by": req_str(r, "triggeredBy"),
                "input": r.get("input").cloned().unwrap_or(Value::Null),
                "output": r.get("output").cloned().unwrap_or(Value::Null),
                "error": opt(error), "started_at": ts(r, "startedAt"),
                "finished_at": ts(r, "finishedAt"), "created_at": ts(r, "createdAt"),
            }))
        })
        .collect();
    let n = insert_rows(
        tx,
        "flow_executions",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("flow_id", "text"),
            ("flow_version", "integer"),
            ("status", "text"),
            ("triggered_by", "text"),
            ("input", "jsonb"),
            ("output", "jsonb"),
            ("error", "text"),
            ("started_at", "timestamptz"),
            ("finished_at", "timestamptz"),
            ("created_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("flow_executions", rows.len(), n);
    if cancelled > 0 {
        report.warn(format!(
            "{cancelled} ejecuciones de flows pendientes de la v0 se importaron como CANCELLED"
        ));
    }

    let rows = src
        .rows("FlowNodeExecution", "\"flowExecutionId\", id")
        .await?;
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| executions.contains(&req_str(r, "flowExecutionId")))
        .map(|r| {
            let mut status = req_str(r, "status");
            if matches!(status.as_str(), "PENDING" | "RUNNING" | "WAITING_INPUT") {
                status = "SKIPPED".into();
            }
            json!({
                "id": req_str(r, "id"), "execution_id": req_str(r, "flowExecutionId"),
                "node_id": req_str(r, "nodeId"), "node_type": req_str(r, "nodeType"),
                "status": status,
                "input": r.get("input").cloned().unwrap_or(Value::Null),
                "output": r.get("output").cloned().unwrap_or(Value::Null),
                "error": opt(get_str(r, "error")),
                "started_at": ts(r, "startedAt"), "finished_at": ts(r, "finishedAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "flow_node_executions",
        &[
            ("id", "text"),
            ("execution_id", "text"),
            ("node_id", "text"),
            ("node_type", "text"),
            ("status", "text"),
            ("input", "jsonb"),
            ("output", "jsonb"),
            ("error", "text"),
            ("started_at", "timestamptz"),
            ("finished_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("flow_node_executions", rows.len(), n);

    // ── Todos (series de recurrencia: padres antes que ocurrencias) ──
    let rows = src.rows("Todo", "\"createdAt\", id").await?;
    let rows: Rows = rows
        .into_iter()
        .filter(|r| {
            let ok = !user(get_str(r, "ownerId")).is_null();
            if !ok {
                report.warn(format!(
                    "todo {} omitido: su dueño no existe",
                    req_str(r, "id")
                ));
            }
            ok
        })
        .collect();
    let tree: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|r| (req_str(r, "id"), get_str(r, "parentTodoId")))
        .collect();
    let (order, broken) = order_by_depth(&tree);
    let broken: HashSet<usize> = broken.into_iter().collect();
    let todos: HashSet<String> = tree.iter().map(|(id, _)| id.clone()).collect();
    let out: Vec<(usize, Value)> = order
        .iter()
        .map(|&(i, d)| {
            let r = &rows[i];
            let client = get_str(r, "clientId").filter(|c| clients.contains(c));
            let visible = boolean(r, "visibleToClient") && client.is_some();
            (
                d,
                json!({
                    "id": tree[i].0, "org_id": org, "owner_id": user(get_str(r, "ownerId")),
                    "title": req_str(r, "title"), "description": opt(get_str(r, "description")),
                    "status": req_str(r, "status"), "priority": int(r, "priority"),
                    "due_at": ts(r, "dueAt"), "alarm_at": ts(r, "alarmAt"),
                    "alarm_sent_at": ts(r, "alarmSentAt"), "rrule": opt(get_str(r, "rrule")),
                    "rrule_until": ts(r, "rruleUntil"),
                    "parent_todo_id": if broken.contains(&i) { Value::Null } else { opt(tree[i].1.clone()) },
                    "process_id": opt(get_str(r, "processId").filter(|p| processes.contains(p))),
                    "visible_to_client": visible, "client_id": opt(client),
                    "completed_at": ts(r, "completedAt"),
                    "created_at": ts(r, "createdAt"), "updated_at": ts(r, "updatedAt"),
                }),
            )
        })
        .collect();
    let n = insert_by_depth(
        tx,
        "todos",
        &[
            ("id", "text"),
            ("org_id", "text"),
            ("owner_id", "text"),
            ("title", "text"),
            ("description", "text"),
            ("status", "text"),
            ("priority", "integer"),
            ("due_at", "timestamptz"),
            ("alarm_at", "timestamptz"),
            ("alarm_sent_at", "timestamptz"),
            ("rrule", "text"),
            ("rrule_until", "timestamptz"),
            ("parent_todo_id", "text"),
            ("process_id", "text"),
            ("visible_to_client", "boolean"),
            ("client_id", "text"),
            ("completed_at", "timestamptz"),
            ("created_at", "timestamptz"),
            ("updated_at", "timestamptz"),
        ],
        out,
    )
    .await?;
    let source_todos = src_count(src, "Todo").await?;
    report.count("todos", source_todos, n);

    let rows = src
        .rows("TodoEvent", "\"todoId\", \"createdAt\", id")
        .await?;
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| todos.contains(&req_str(r, "todoId")))
        .map(|r| {
            json!({
                "id": req_str(r, "id"), "todo_id": req_str(r, "todoId"), "type": req_str(r, "type"),
                "actor_id": user(get_str(r, "actorId")), "reason": opt(get_str(r, "reason")),
                "created_at": ts(r, "createdAt"),
            })
        })
        .collect();
    let n = insert_rows(
        tx,
        "todo_events",
        &[
            ("id", "text"),
            ("todo_id", "text"),
            ("type", "text"),
            ("actor_id", "text"),
            ("reason", "text"),
            ("created_at", "timestamptz"),
        ],
        &out,
    )
    .await?;
    report.count("todo_events", rows.len(), n);

    let rows = src.rows("TodoTag", "\"todoId\", \"tagId\"").await?;
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| todos.contains(&req_str(r, "todoId")) && tags.contains(&req_str(r, "tagId")))
        .map(|r| json!({ "todo_id": req_str(r, "todoId"), "tag_id": req_str(r, "tagId") }))
        .collect();
    let n = insert_rows(
        tx,
        "todo_tags",
        &[("todo_id", "text"), ("tag_id", "text")],
        &out,
    )
    .await?;
    report.count("todo_tags", rows.len(), n);

    // ── Comprobación de secretos de la v0 ──
    if report.legacy_encrypted_values > 0 {
        let sample: Vec<(String,)> = sqlx::query_as(
            "SELECT v FROM (
               SELECT access_token_enc AS v FROM oauth_accounts
               UNION ALL SELECT refresh_token_enc FROM oauth_accounts
               UNION ALL SELECT webhook_secret_enc FROM repo_bindings
             ) s WHERE v LIKE 'enc:v1:%'",
        )
        .fetch_all(&mut *tx)
        .await?;
        let unreadable = sample
            .iter()
            .filter(|(v,)| keyring.decrypt(v).is_err())
            .count();
        if unreadable > 0 {
            report.warn(format!(
                "{unreadable} valores enc:v1 no se pueden descifrar con la configuración actual: \
                 pon en KIMEKU_LEGACY_ENCRYPTION_KEY la INTEGRATIONS_ENCRYPTION_KEY de la v0"
            ));
        }
    }

    // ── Trazabilidad: una entrada de resumen por tipo de entidad ──
    for (entity, e) in &report.entities {
        if e.imported == 0 {
            continue;
        }
        sqlx::query(
            "INSERT INTO activity_log (org_id, entity_type, entity_id, action, actor_kind, after, reason)
             VALUES ($1, $2, 'v0', 'migrated', 'system', $3, 'kimeku migrate-from-v0')",
        )
        .bind(&org_id)
        .bind(entity)
        .bind(json!({ "imported": e.imported, "source": e.source, "skipped": e.skipped }))
        .execute(&mut *tx)
        .await?;
    }

    Ok(report)
}

async fn src_count(src: &mut Source, table: &'static str) -> anyhow::Result<usize> {
    if !src.present.contains(table) {
        return Ok(0);
    }
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM \"{table}\""
    )))
    .fetch_one(&mut src.conn)
    .await?;
    Ok(n as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(v: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.map(str::to_owned)))
            .collect()
    }

    #[test]
    fn depth_order_parents_first() {
        let it = items(&[("c", Some("b")), ("b", Some("a")), ("a", None), ("x", None)]);
        let (order, broken) = order_by_depth(&it);
        assert!(broken.is_empty());
        let ids: Vec<(&str, usize)> = order.iter().map(|&(i, d)| (it[i].0.as_str(), d)).collect();
        assert_eq!(ids, [("a", 0), ("x", 0), ("b", 1), ("c", 2)]);
    }

    #[test]
    fn depth_order_breaks_cycles_and_orphans() {
        let it = items(&[
            ("a", Some("b")),
            ("b", Some("a")),
            ("o", Some("missing")),
            ("s", Some("s")),
        ]);
        let (order, mut broken) = order_by_depth(&it);
        broken.sort();
        assert_eq!(order.len(), 4);
        // Un enlace del ciclo, el huérfano y el que se apunta a sí mismo.
        assert_eq!(broken.len(), 3);
        assert!(broken.contains(&2) && broken.contains(&3));
        let depth: HashMap<&str, usize> =
            order.iter().map(|&(i, d)| (it[i].0.as_str(), d)).collect();
        assert_eq!(depth["a"] + depth["b"], 1);
    }

    #[test]
    fn timestamps_get_utc_suffix() {
        let m: Map<String, Value> = serde_json::from_value(json!({
            "a": "2026-01-02T03:04:05.123", "b": "2026-01-02T03:04:05Z", "c": null,
            "d": "2026-01-02T03:04:05.123+00:00"
        }))
        .unwrap();
        assert_eq!(ts(&m, "a"), json!("2026-01-02T03:04:05.123Z"));
        assert_eq!(ts(&m, "b"), json!("2026-01-02T03:04:05Z"));
        assert_eq!(ts(&m, "c"), Value::Null);
        assert_eq!(ts(&m, "d"), json!("2026-01-02T03:04:05.123+00:00"));
        assert_eq!(ts(&m, "zz"), Value::Null);
    }
}
