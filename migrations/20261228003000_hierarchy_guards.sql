-- Kimeku 0.2 — guardas de jerarquía adicionales.
--   * Organigrama: impide ciclos (equivalente a kimeku_processes_no_cycle) y padres de otra organización.
--   * Procesos: impide padres de otra organización (defensa en profundidad; la app ya lo valida).

CREATE OR REPLACE FUNCTION kimeku_org_nodes_no_cycle() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.parent_id IS NOT NULL AND (TG_OP = 'INSERT' OR NEW.parent_id IS DISTINCT FROM OLD.parent_id) THEN
    IF NOT EXISTS (SELECT 1 FROM org_nodes WHERE id = NEW.parent_id AND org_id = NEW.org_id) THEN
      RAISE EXCEPTION 'org node parent in another organization' USING ERRCODE = 'check_violation';
    END IF;
    IF EXISTS (
      WITH RECURSIVE up(id, parent_id) AS (
        SELECT id, parent_id FROM org_nodes WHERE id = NEW.parent_id
        UNION ALL
        SELECT n.id, n.parent_id FROM org_nodes n JOIN up ON n.id = up.parent_id
      ) SELECT 1 FROM up WHERE id = NEW.id
    ) THEN
      RAISE EXCEPTION 'org node hierarchy cycle' USING ERRCODE = 'check_violation';
    END IF;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER org_nodes_no_cycle BEFORE INSERT OR UPDATE OF parent_id ON org_nodes
  FOR EACH ROW EXECUTE FUNCTION kimeku_org_nodes_no_cycle();

CREATE INDEX IF NOT EXISTS org_nodes_org_parent_idx ON org_nodes(org_id, parent_id, position);

CREATE OR REPLACE FUNCTION kimeku_processes_same_org_parent() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.parent_id IS NOT NULL AND (TG_OP = 'INSERT' OR NEW.parent_id IS DISTINCT FROM OLD.parent_id) THEN
    IF NOT EXISTS (SELECT 1 FROM processes WHERE id = NEW.parent_id AND org_id = NEW.org_id) THEN
      RAISE EXCEPTION 'process parent in another organization' USING ERRCODE = 'check_violation';
    END IF;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER processes_same_org_parent BEFORE INSERT OR UPDATE OF parent_id ON processes
  FOR EACH ROW EXECUTE FUNCTION kimeku_processes_same_org_parent();
