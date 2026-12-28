-- Flows: índice para el límite de ejecuciones en curso por organización (el worker cuenta
-- las ejecuciones RUNNING con lease vigente de la organización al reclamar).
CREATE INDEX flow_executions_running_org_idx ON flow_executions(org_id, locked_until)
  WHERE status = 'RUNNING';

-- Archivos: cuota de pendientes por usuario (se cuentan al subir).
CREATE INDEX files_pending_uploader_idx ON files(uploaded_by) WHERE status = 'pending';
