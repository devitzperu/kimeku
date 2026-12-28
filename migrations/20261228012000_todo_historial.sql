-- Historial (ejecución del proceso) iniciado desde una actividad
-- (`POST /api/todos/{id}/start-historial`). Si se borra el historial, la actividad queda
-- sin vínculo; si se borra la actividad, el historial se conserva.
ALTER TABLE todos
  ADD COLUMN historial_id TEXT REFERENCES historiales(id) ON DELETE SET NULL;

CREATE UNIQUE INDEX todos_historial_idx ON todos(historial_id) WHERE historial_id IS NOT NULL;
