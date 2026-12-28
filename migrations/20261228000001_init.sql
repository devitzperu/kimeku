-- Kimeku 0.2 — esquema inicial (Rust).
-- Requiere PostgreSQL >= 18 (usa uuidv7() nativo). Recomendado: 19.
-- Convenciones:
--   * ids TEXT: uuidv7() para filas nuevas; se conservan los cuid de la v0 al migrar.
--   * timestamps timestamptz.
--   * "enums" como TEXT + CHECK (más simple con sqlx en runtime y con migraciones).
--   * Toda tabla de negocio lleva org_id (single-tenant hoy, multi-tenant posible).
--   * created_by / owner_id explícitos: base del modelo de pertenencia (crate kimeku-authz).

CREATE EXTENSION IF NOT EXISTS citext;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS unaccent;

-- unaccent() no es IMMUTABLE; envoltorio para poder usarlo en índices.
CREATE OR REPLACE FUNCTION kimeku_unaccent(text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
  AS $$ SELECT public.unaccent('public.unaccent'::regdictionary, $1) $$;

CREATE OR REPLACE FUNCTION kimeku_touch_updated_at() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  NEW.updated_at := now();
  RETURN NEW;
END $$;

-- ───────────────────────── Organización e identidad ─────────────────────────

CREATE TABLE organizations (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  name        TEXT NOT NULL,
  slug        TEXT NOT NULL UNIQUE,
  settings    JSONB NOT NULL DEFAULT '{}'::jsonb,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE clients (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  description TEXT,
  created_by  TEXT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX clients_org_idx ON clients(org_id);

CREATE TABLE users (
  id            TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id        TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  name          TEXT NOT NULL,
  email         CITEXT NOT NULL,
  password_hash TEXT,                       -- NULL: solo OAuth o cuenta de servicio
  role          TEXT NOT NULL DEFAULT 'VIEWER'
                CHECK (role IN ('ADMIN','EDITOR','VIEWER','CLIENT')),
  client_id     TEXT REFERENCES clients(id) ON DELETE SET NULL,
  is_service    BOOLEAN NOT NULL DEFAULT false,  -- cuenta de servicio (sin login)
  avatar_file_id TEXT,
  disabled_at   timestamptz,
  last_login_at timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT users_email_org_uniq UNIQUE (org_id, email),
  -- un CLIENT siempre tiene cliente; los demás roles nunca
  CONSTRAINT users_client_role_chk CHECK ((role = 'CLIENT') = (client_id IS NOT NULL))
);
CREATE INDEX users_client_idx ON users(client_id);
ALTER TABLE clients ADD CONSTRAINT clients_created_by_fk
  FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL;

-- Sesiones de navegador: cookie opaca; en BD solo el SHA-256 del token.
CREATE TABLE sessions (
  id            TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  token_hash    BYTEA NOT NULL UNIQUE,
  csrf_token    TEXT NOT NULL,
  user_agent    TEXT,
  ip            INET,
  created_at    timestamptz NOT NULL DEFAULT now(),
  last_seen_at  timestamptz NOT NULL DEFAULT now(),
  expires_at    timestamptz NOT NULL,
  revoked_at    timestamptz
);
CREATE INDEX sessions_user_idx ON sessions(user_id);
CREATE INDEX sessions_expires_idx ON sessions(expires_at);

-- Invitaciones (registro por invitación por defecto).
CREATE TABLE invitations (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  email       CITEXT NOT NULL,
  role        TEXT NOT NULL CHECK (role IN ('ADMIN','EDITOR','VIEWER','CLIENT')),
  client_id   TEXT REFERENCES clients(id) ON DELETE CASCADE,
  token_hash  BYTEA NOT NULL UNIQUE,
  invited_by  TEXT REFERENCES users(id) ON DELETE SET NULL,
  expires_at  timestamptz NOT NULL,
  accepted_at timestamptz,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT invitations_client_role_chk CHECK ((role = 'CLIENT') = (client_id IS NOT NULL))
);

-- Tokens de un solo uso (restablecer contraseña, verificación).
CREATE TABLE one_time_tokens (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  purpose     TEXT NOT NULL CHECK (purpose IN ('password_reset','email_verify')),
  token_hash  BYTEA NOT NULL UNIQUE,
  expires_at  timestamptz NOT NULL,
  used_at     timestamptz,
  created_at  timestamptz NOT NULL DEFAULT now()
);

-- Cuentas OAuth (GitHub/GitLab). Tokens cifrados con formato enc:v2:<kid>:...
CREATE TABLE oauth_accounts (
  id                  TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  user_id             TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  provider            TEXT NOT NULL CHECK (provider IN ('github','gitlab')),
  provider_account_id TEXT NOT NULL,
  provider_base_url   TEXT,             -- GitLab self-hosted
  access_token_enc    TEXT,
  refresh_token_enc   TEXT,
  expires_at          timestamptz,
  scope               TEXT,
  created_at          timestamptz NOT NULL DEFAULT now(),
  updated_at          timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT oauth_accounts_uniq UNIQUE (provider, provider_account_id)
);
CREATE INDEX oauth_accounts_user_idx ON oauth_accounts(user_id);

-- API keys: kmk_live_<prefix>_<secret>. Se guarda SHA-256 (v2) o bcrypt (legado v0).
CREATE TABLE api_keys (
  id            TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id        TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name          TEXT NOT NULL,
  prefix        TEXT NOT NULL UNIQUE,
  hash_algo     TEXT NOT NULL DEFAULT 'sha256' CHECK (hash_algo IN ('sha256','bcrypt')),
  key_hash      TEXT NOT NULL,
  scopes        TEXT[] NOT NULL DEFAULT '{}',
  created_by    TEXT REFERENCES users(id) ON DELETE SET NULL,
  last_used_at  timestamptz,
  expires_at    timestamptz,
  revoked_at    timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX api_keys_user_idx ON api_keys(user_id);

CREATE TABLE push_subscriptions (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  endpoint    TEXT NOT NULL UNIQUE,
  p256dh      TEXT NOT NULL,
  auth        TEXT NOT NULL,
  user_agent  TEXT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  last_seen_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX push_subscriptions_user_idx ON push_subscriptions(user_id);

-- ───────────────────────── Estructura organizacional ─────────────────────────

CREATE TABLE areas (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  description TEXT,
  created_by  TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX areas_org_idx ON areas(org_id);

CREATE TABLE area_members (
  area_id     TEXT NOT NULL REFERENCES areas(id) ON DELETE CASCADE,
  user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (area_id, user_id)
);
CREATE INDEX area_members_user_idx ON area_members(user_id);

CREATE TABLE org_nodes (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  title       TEXT,
  parent_id   TEXT REFERENCES org_nodes(id) ON DELETE SET NULL,
  user_id     TEXT UNIQUE REFERENCES users(id) ON DELETE SET NULL,
  position    INTEGER NOT NULL DEFAULT 0,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT org_nodes_not_self CHECK (parent_id IS NULL OR parent_id <> id)
);
CREATE INDEX org_nodes_parent_idx ON org_nodes(parent_id);

CREATE TABLE tags (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  color       TEXT NOT NULL DEFAULT '#c2664a' CHECK (color ~ '^#[0-9a-fA-F]{6}$'),
  CONSTRAINT tags_name_org_uniq UNIQUE (org_id, name)
);

-- ───────────────────────── Archivos (entidad propia) ─────────────────────────

CREATE TABLE files (
  id            TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id        TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  uploaded_by   TEXT REFERENCES users(id) ON DELETE SET NULL,
  storage_key   TEXT NOT NULL UNIQUE,     -- ruta relativa generada por el servidor
  original_name TEXT NOT NULL,
  mime_type     TEXT NOT NULL,            -- detectado por contenido
  size_bytes    BIGINT NOT NULL CHECK (size_bytes >= 0),
  sha256        BYTEA NOT NULL,
  status        TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','attached')),
  created_at    timestamptz NOT NULL DEFAULT now(),
  attached_at   timestamptz
);
CREATE INDEX files_pending_idx ON files(created_at) WHERE status = 'pending';

-- Un archivo pertenece exactamente a un recurso padre.
CREATE TABLE attachments (
  id                 TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  file_id            TEXT NOT NULL UNIQUE REFERENCES files(id) ON DELETE CASCADE,
  process_id         TEXT,
  bitacora_id        TEXT,
  historial_step_id  TEXT,
  created_at         timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT attachments_one_parent CHECK (
    num_nonnulls(process_id, bitacora_id, historial_step_id) = 1
  )
);
ALTER TABLE users ADD CONSTRAINT users_avatar_fk
  FOREIGN KEY (avatar_file_id) REFERENCES files(id) ON DELETE SET NULL;

-- ───────────────────────── Procesos ─────────────────────────

CREATE TABLE processes (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  title       TEXT NOT NULL,
  description TEXT,
  -- pasos estructurados (base para ejecución y futuros agentes guía)
  steps       JSONB NOT NULL DEFAULT '[]'::jsonb,
  parent_id   TEXT REFERENCES processes(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL DEFAULT 0,
  version     INTEGER NOT NULL DEFAULT 1,
  created_by  TEXT REFERENCES users(id) ON DELETE SET NULL,
  updated_by  TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now(),
  search      tsvector GENERATED ALWAYS AS (
                setweight(to_tsvector('spanish', kimeku_unaccent(coalesce(title,''))), 'A') ||
                setweight(to_tsvector('spanish', kimeku_unaccent(coalesce(description,''))), 'B')
              ) STORED,
  CONSTRAINT processes_not_self CHECK (parent_id IS NULL OR parent_id <> id)
);
CREATE INDEX processes_org_parent_idx ON processes(org_id, parent_id, position);
CREATE INDEX processes_search_idx ON processes USING gin(search);
CREATE INDEX processes_title_trgm_idx ON processes USING gin (kimeku_unaccent(title) gin_trgm_ops);

-- Impide ciclos en la jerarquía (cualquier camino: mover, reordenar, API).
CREATE OR REPLACE FUNCTION kimeku_processes_no_cycle() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.parent_id IS NOT NULL AND (TG_OP = 'INSERT' OR NEW.parent_id IS DISTINCT FROM OLD.parent_id) THEN
    IF EXISTS (
      WITH RECURSIVE up(id, parent_id) AS (
        SELECT id, parent_id FROM processes WHERE id = NEW.parent_id
        UNION ALL
        SELECT p.id, p.parent_id FROM processes p JOIN up ON p.id = up.parent_id
      ) SELECT 1 FROM up WHERE id = NEW.id
    ) THEN
      RAISE EXCEPTION 'process hierarchy cycle' USING ERRCODE = 'check_violation';
    END IF;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER processes_no_cycle BEFORE INSERT OR UPDATE OF parent_id ON processes
  FOR EACH ROW EXECUTE FUNCTION kimeku_processes_no_cycle();

CREATE TABLE process_areas (
  process_id TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
  area_id    TEXT NOT NULL REFERENCES areas(id) ON DELETE CASCADE,
  PRIMARY KEY (process_id, area_id)
);
CREATE INDEX process_areas_area_idx ON process_areas(area_id);

CREATE TABLE process_clients (
  process_id TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
  client_id  TEXT NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
  PRIMARY KEY (process_id, client_id)
);
CREATE INDEX process_clients_client_idx ON process_clients(client_id);

CREATE TABLE process_tags (
  process_id TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
  tag_id     TEXT NOT NULL REFERENCES tags(id) ON DELETE RESTRICT,
  PRIMARY KEY (process_id, tag_id)
);

CREATE TABLE process_code_blocks (
  id              TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  process_id      TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
  language        TEXT NOT NULL,
  path            TEXT,
  cached_code     TEXT NOT NULL DEFAULT '',
  last_sha        TEXT,
  last_commit_sha TEXT,
  description     TEXT,
  position        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX process_code_blocks_process_idx ON process_code_blocks(process_id);

-- Instantánea completa por versión (contenido + jerarquía + relaciones).
CREATE TABLE process_versions (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  process_id  TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
  version     INTEGER NOT NULL,
  data        JSONB NOT NULL,
  note        TEXT,
  edited_by   TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT process_versions_uniq UNIQUE (process_id, version)
);

CREATE TABLE repo_bindings (
  id                 TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  process_id         TEXT NOT NULL UNIQUE REFERENCES processes(id) ON DELETE CASCADE,
  provider           TEXT NOT NULL CHECK (provider IN ('github','gitlab')),
  base_url           TEXT,
  repo_full_name     TEXT NOT NULL,
  default_branch     TEXT NOT NULL DEFAULT 'main',
  base_path          TEXT NOT NULL DEFAULT '',
  webhook_id         TEXT,
  webhook_secret_enc TEXT,
  webhook_active     BOOLEAN NOT NULL DEFAULT false,
  created_by         TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX repo_bindings_repo_idx ON repo_bindings(provider, repo_full_name);

-- ───────────────────────── Bitácora ─────────────────────────

CREATE TABLE bitacoras (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  title       TEXT NOT NULL,
  description TEXT,
  version     INTEGER NOT NULL DEFAULT 1,
  author_id   TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now(),
  search      tsvector GENERATED ALWAYS AS (
                setweight(to_tsvector('spanish', kimeku_unaccent(coalesce(title,''))), 'A') ||
                setweight(to_tsvector('spanish', kimeku_unaccent(coalesce(description,''))), 'B')
              ) STORED
);
CREATE INDEX bitacoras_org_idx ON bitacoras(org_id, created_at DESC);
CREATE INDEX bitacoras_search_idx ON bitacoras USING gin(search);

CREATE TABLE bitacora_processes (
  bitacora_id TEXT NOT NULL REFERENCES bitacoras(id) ON DELETE CASCADE,
  process_id  TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
  PRIMARY KEY (bitacora_id, process_id)
);

CREATE TABLE bitacora_versions (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  bitacora_id TEXT NOT NULL REFERENCES bitacoras(id) ON DELETE CASCADE,
  version     INTEGER NOT NULL,
  data        JSONB NOT NULL,
  note        TEXT,
  edited_by   TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT bitacora_versions_uniq UNIQUE (bitacora_id, version)
);

ALTER TABLE attachments
  ADD CONSTRAINT attachments_process_fk FOREIGN KEY (process_id) REFERENCES processes(id) ON DELETE CASCADE,
  ADD CONSTRAINT attachments_bitacora_fk FOREIGN KEY (bitacora_id) REFERENCES bitacoras(id) ON DELETE CASCADE;

-- ───────────────────────── Historial (ejecución manual de procesos) ─────────────────────────

CREATE TABLE historiales (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  title       TEXT NOT NULL,
  process_id  TEXT NOT NULL REFERENCES processes(id) ON DELETE RESTRICT,
  process_version INTEGER,                -- versión del proceso que se ejecutó
  owner_id    TEXT REFERENCES users(id) ON DELETE SET NULL,
  status      TEXT NOT NULL DEFAULT 'PENDING'
              CHECK (status IN ('PENDING','IN_PROGRESS','COMPLETED','CANCELLED')),
  notes       TEXT,
  started_at  timestamptz,
  finished_at timestamptz,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX historiales_org_idx ON historiales(org_id, created_at DESC);
CREATE INDEX historiales_process_idx ON historiales(process_id);

CREATE TABLE historial_steps (
  id           TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  historial_id TEXT NOT NULL REFERENCES historiales(id) ON DELETE CASCADE,
  process_id   TEXT NOT NULL REFERENCES processes(id) ON DELETE RESTRICT,
  position     INTEGER NOT NULL,
  status       TEXT NOT NULL DEFAULT 'PENDING'
               CHECK (status IN ('PENDING','IN_PROGRESS','COMPLETED','SKIPPED')),
  notes        TEXT,
  started_at   timestamptz,
  finished_at  timestamptz
);
CREATE INDEX historial_steps_historial_idx ON historial_steps(historial_id, position);

CREATE TABLE historial_step_comments (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  step_id     TEXT NOT NULL REFERENCES historial_steps(id) ON DELETE CASCADE,
  author_id   TEXT REFERENCES users(id) ON DELETE SET NULL,
  content     TEXT NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX historial_step_comments_step_idx ON historial_step_comments(step_id);

ALTER TABLE attachments
  ADD CONSTRAINT attachments_step_fk FOREIGN KEY (historial_step_id) REFERENCES historial_steps(id) ON DELETE CASCADE;

-- ───────────────────────── Flows (definición, versiones y ejecución) ─────────────────────────

CREATE TABLE flow_definitions (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id      TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  process_id  TEXT NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  version     INTEGER NOT NULL DEFAULT 1,
  nodes       JSONB NOT NULL DEFAULT '[]'::jsonb,
  edges       JSONB NOT NULL DEFAULT '[]'::jsonb,
  triggers    JSONB NOT NULL DEFAULT '[]'::jsonb,
  -- secreto del webhook de disparo: hash SHA-256 (se muestra una sola vez)
  webhook_token_hash BYTEA,
  active      BOOLEAN NOT NULL DEFAULT true,
  created_by  TEXT REFERENCES users(id) ON DELETE SET NULL,
  updated_by  TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX flow_definitions_process_idx ON flow_definitions(process_id);

-- Historial de versiones de cada flow (antes se perdía).
CREATE TABLE flow_versions (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  flow_id     TEXT NOT NULL REFERENCES flow_definitions(id) ON DELETE CASCADE,
  version     INTEGER NOT NULL,
  name        TEXT NOT NULL,
  nodes       JSONB NOT NULL,
  edges       JSONB NOT NULL,
  triggers    JSONB NOT NULL,
  note        TEXT,
  edited_by   TEXT REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT flow_versions_uniq UNIQUE (flow_id, version)
);

CREATE TABLE flow_executions (
  id            TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id        TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  flow_id       TEXT NOT NULL REFERENCES flow_definitions(id) ON DELETE CASCADE,
  flow_version  INTEGER NOT NULL,         -- versión exacta que se ejecutó
  status        TEXT NOT NULL DEFAULT 'PENDING'
                CHECK (status IN ('PENDING','RUNNING','WAITING_INPUT','COMPLETED','FAILED','CANCELLED')),
  triggered_by  TEXT NOT NULL,            -- 'webhook' | 'manual' | 'schedule' | 'api'
  triggered_by_user TEXT REFERENCES users(id) ON DELETE SET NULL,
  input         JSONB,
  output        JSONB,
  error         TEXT,
  attempts      INTEGER NOT NULL DEFAULT 0,
  locked_by     TEXT,
  locked_until  timestamptz,
  run_after     timestamptz NOT NULL DEFAULT now(),
  started_at    timestamptz,
  finished_at   timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX flow_executions_queue_idx ON flow_executions(run_after)
  WHERE status IN ('PENDING','RUNNING');
CREATE INDEX flow_executions_flow_idx ON flow_executions(flow_id, created_at DESC);

CREATE TABLE flow_node_executions (
  id                TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  execution_id      TEXT NOT NULL REFERENCES flow_executions(id) ON DELETE CASCADE,
  node_id           TEXT NOT NULL,
  node_type         TEXT NOT NULL,
  status            TEXT NOT NULL DEFAULT 'PENDING'
                    CHECK (status IN ('PENDING','RUNNING','COMPLETED','FAILED','SKIPPED','WAITING_INPUT')),
  input             JSONB,
  output            JSONB,
  error             TEXT,
  attempt           INTEGER NOT NULL DEFAULT 1,
  completed_by      TEXT REFERENCES users(id) ON DELETE SET NULL,  -- pasos humanos
  started_at        timestamptz,
  finished_at       timestamptz
);
CREATE INDEX flow_node_executions_exec_idx ON flow_node_executions(execution_id);

-- ───────────────────────── Todos (actividades del día a día) ─────────────────────────

CREATE TABLE todos (
  id                TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  org_id            TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  owner_id          TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  title             TEXT NOT NULL,
  description       TEXT,
  status            TEXT NOT NULL DEFAULT 'PENDING'
                    CHECK (status IN ('PENDING','IN_PROGRESS','COMPLETED','CANCELLED')),
  priority          INTEGER NOT NULL DEFAULT 0,
  due_at            timestamptz,
  alarm_at          timestamptz,
  alarm_sent_at     timestamptz,
  rrule             TEXT,
  rrule_until       timestamptz,
  parent_todo_id    TEXT REFERENCES todos(id) ON DELETE CASCADE,
  process_id        TEXT REFERENCES processes(id) ON DELETE SET NULL,
  visible_to_client BOOLEAN NOT NULL DEFAULT false,
  client_id         TEXT REFERENCES clients(id) ON DELETE SET NULL,
  completed_at      timestamptz,
  created_at        timestamptz NOT NULL DEFAULT now(),
  updated_at        timestamptz NOT NULL DEFAULT now(),
  search            tsvector GENERATED ALWAYS AS (
                      setweight(to_tsvector('spanish', kimeku_unaccent(coalesce(title,''))), 'A') ||
                      setweight(to_tsvector('spanish', kimeku_unaccent(coalesce(description,''))), 'B')
                    ) STORED,
  CONSTRAINT todos_client_visibility_chk CHECK (NOT visible_to_client OR client_id IS NOT NULL)
);
CREATE INDEX todos_owner_idx ON todos(owner_id, status, due_at);
CREATE INDEX todos_alarm_idx ON todos(alarm_at) WHERE alarm_sent_at IS NULL AND status = 'PENDING';
CREATE INDEX todos_process_idx ON todos(process_id);
CREATE INDEX todos_parent_idx ON todos(parent_todo_id);
CREATE INDEX todos_portal_idx ON todos(client_id, status, due_at) WHERE visible_to_client;
CREATE INDEX todos_search_idx ON todos USING gin(search);

CREATE TABLE todo_events (
  id          TEXT PRIMARY KEY DEFAULT uuidv7()::text,
  todo_id     TEXT NOT NULL REFERENCES todos(id) ON DELETE CASCADE,
  type        TEXT NOT NULL CHECK (type IN ('CREATED','STARTED','PAUSED','COMPLETED','REOPENED','CANCELLED')),
  actor_id    TEXT REFERENCES users(id) ON DELETE SET NULL,
  reason      TEXT,
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX todo_events_todo_idx ON todo_events(todo_id, created_at);

CREATE TABLE todo_tags (
  todo_id TEXT NOT NULL REFERENCES todos(id) ON DELETE CASCADE,
  tag_id  TEXT NOT NULL REFERENCES tags(id) ON DELETE RESTRICT,
  PRIMARY KEY (todo_id, tag_id)
);

-- ───────────────────────── Trazabilidad común ─────────────────────────

-- Línea de tiempo única: qué cambió, quién, cuándo y por qué.
-- Alimenta las líneas de tiempo de la UI, la auditoría y (a futuro) a los agentes guía.
CREATE TABLE activity_log (
  id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  org_id       TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  entity_type  TEXT NOT NULL,   -- 'process' | 'flow' | 'bitacora' | 'historial' | 'todo' | 'file' | 'user' | ...
  entity_id    TEXT NOT NULL,
  action       TEXT NOT NULL,   -- 'created' | 'updated' | 'moved' | 'reordered' | 'deleted' | 'restored' | 'downloaded' | ...
  actor_id     TEXT REFERENCES users(id) ON DELETE SET NULL,
  actor_kind   TEXT NOT NULL DEFAULT 'user' CHECK (actor_kind IN ('user','api_key','system')),
  api_key_id   TEXT,
  before       JSONB,
  after        JSONB,
  reason       TEXT,
  created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX activity_log_entity_idx ON activity_log(entity_type, entity_id, created_at DESC);
CREATE INDEX activity_log_org_idx ON activity_log(org_id, created_at DESC);
CREATE INDEX activity_log_actor_idx ON activity_log(actor_id, created_at DESC);

-- Locks lógicos de tareas programadas (además de pg_advisory_lock).
CREATE TABLE scheduler_runs (
  job_name     TEXT PRIMARY KEY,
  last_run_at  timestamptz,
  last_status  TEXT,
  last_error   TEXT
);

-- updated_at automático
DO $$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['organizations','clients','users','oauth_accounts','areas','org_nodes',
                           'processes','repo_bindings','bitacoras','historiales','flow_definitions','todos']
  LOOP
    EXECUTE format('CREATE TRIGGER %I_touch BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION kimeku_touch_updated_at()', t, t);
  END LOOP;
END $$;
