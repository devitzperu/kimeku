-- Flows: disparadores cron (planificador `jobs::flow_scheduler`).

-- Programación de cada disparador cron de un flow. La definición sigue en
-- `flow_definitions.triggers` ({"type":"cron","config":{"expression","timezone"}}); esta tabla
-- es su estado de ejecución y se sincroniza al guardar, restaurar, activar y desactivar.
-- `trigger_key` = SHA-256 (hex, 32) de la expresión normalizada y la zona: cambiar la
-- expresión o la zona es un disparador nuevo.
CREATE TABLE flow_cron_triggers (
  flow_id      TEXT NOT NULL REFERENCES flow_definitions(id) ON DELETE CASCADE,
  org_id       TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  trigger_key  TEXT NOT NULL,
  expression   TEXT NOT NULL,
  timezone     TEXT NOT NULL,
  -- próxima ocurrencia pendiente; NULL = no programado (flow desactivado)
  next_run_at  timestamptz,
  -- última ocurrencia encolada (informativo)
  last_scheduled_for timestamptz,
  created_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (flow_id, trigger_key)
);
CREATE INDEX flow_cron_triggers_due_idx ON flow_cron_triggers(next_run_at)
  WHERE next_run_at IS NOT NULL;

-- Ocurrencia cron que originó la ejecución: como mucho una ejecución por
-- (flow, disparador, ocurrencia), aunque corran dos planificadores a la vez.
ALTER TABLE flow_executions
  ADD COLUMN cron_trigger_key TEXT,
  ADD COLUMN scheduled_for timestamptz,
  ADD CONSTRAINT flow_executions_cron_pair CHECK ((cron_trigger_key IS NULL) = (scheduled_for IS NULL)),
  ADD CONSTRAINT flow_executions_triggered_by_check
    CHECK (triggered_by IN ('manual', 'api', 'webhook', 'cron'));
CREATE UNIQUE INDEX flow_executions_cron_slot_uniq
  ON flow_executions(flow_id, cron_trigger_key, scheduled_for)
  WHERE scheduled_for IS NOT NULL;

-- Lista global de ejecuciones (`GET /api/flow-executions`): por organización, más recientes primero.
CREATE INDEX flow_executions_org_idx ON flow_executions(org_id, id DESC);
