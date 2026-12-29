-- Flows: motor de ejecución y versiones (agente de flows).
-- Aditivo sobre 20261228000001_init.sql.

-- Nota del cambio que produjo la versión actual (se copia a flow_versions al crear la siguiente).
ALTER TABLE flow_definitions ADD COLUMN version_note TEXT;
CREATE INDEX flow_definitions_org_idx ON flow_definitions(org_id, id DESC);

-- Contexto de la ejecución ({input, vars, nodes, execution}); lo escribe solo el worker
-- que tiene el lease, en la misma transacción que el registro del nodo.
ALTER TABLE flow_executions ADD COLUMN context JSONB;

CREATE INDEX flow_node_executions_exec_node_idx
  ON flow_node_executions(execution_id, node_id, attempt);
