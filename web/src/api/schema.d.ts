// Generado por `bun run gen:api-types` desde openapi.json. No editar a mano.

export interface paths {
    "/api/activity": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Registro de auditoría de la organización (solo ADMIN). */
        get: operations["list_activity"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/activity/feed": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Actividad reciente de lo que quien consulta puede ver: procesos visibles (regla de
         *     áreas), bitácoras que puede leer, y actividades e historiales propios y de sus
         *     subordinados en el organigrama. Nunca de otra organización. `CLIENT`: 403.
         *     La autorización se resuelve en la consulta SQL. Sin antes/después (usar la línea de
         *     tiempo de cada entidad).
         */
        get: operations["activity_feed"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/api-keys": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_keys"];
        put?: never;
        post: operations["create_key"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/api-keys/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete: operations["revoke_key"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/areas": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Áreas de la organización (usuarios internos). */
        get: operations["list_areas"];
        put?: never;
        /** Crea un área (ADMIN). */
        post: operations["create_area"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/areas/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Un área (usuarios internos). */
        get: operations["get_area"];
        /** Edita un área (ADMIN). */
        put: operations["update_area"];
        post?: never;
        /** Borra un área (ADMIN). Sus procesos dejan de estar limitados por ella. */
        delete: operations["delete_area"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/areas/{id}/members": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Miembros de un área (ADMIN). */
        get: operations["list_members"];
        put?: never;
        /** Agrega un miembro (ADMIN). Solo usuarios internos de la organización. */
        post: operations["add_member"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/areas/{id}/members/{user_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /** Quita un miembro (ADMIN). */
        delete: operations["remove_member"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/invitations/{token}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["get_invitation"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/invitations/{token}/accept": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["accept_invitation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/login": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["login"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/logout": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["logout"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["me"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/password": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["change_password"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/register": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["register"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/auth/scopes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Scopes que quien consulta puede conceder a una API key propia (según su rol). Vacío
         *     para `CLIENT` y con una API key (las claves se crean solo con sesión de navegador).
         */
        get: operations["grantable_scopes"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/bitacora": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Lista las bitácoras visibles (todas sus procesos vinculados visibles), de la más reciente a la más antigua. */
        get: operations["list_bitacoras"];
        put?: never;
        /** Crea una bitácora (EDITOR+). Autor = quien la crea. */
        post: operations["create_bitacora"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/bitacora/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Detalle de una bitácora (con procesos, adjuntos y número de versiones). */
        get: operations["get_bitacora"];
        put?: never;
        post?: never;
        /** Borra una bitácora (ADMIN), con sus versiones y adjuntos. */
        delete: operations["delete_bitacora"];
        options?: never;
        head?: never;
        /** Edita una bitácora (autor EDITOR+ o ADMIN). Guarda la versión anterior. */
        patch: operations["update_bitacora"];
        trace?: never;
    };
    "/api/bitacora/{id}/activity": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Línea de tiempo de una bitácora (`activity_log`). */
        get: operations["bitacora_activity"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/bitacora/{id}/versions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Versiones anteriores de una bitácora (más reciente primero). */
        get: operations["bitacora_list_versions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/bitacora/{id}/versions/{a}/diff/{b}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Diferencias por campo entre dos versiones (diff por líneas en título y descripción).
         *     `a` y `b` son números de versión o `current`.
         */
        get: operations["diff_bitacora_versions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/bitacora/{id}/versions/{version}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Una versión anterior, con su instantánea completa. */
        get: operations["bitacora_get_version"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/bitacora/{id}/versions/{version}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Restaura título, descripción y procesos vinculados de una versión anterior como una
         *     versión nueva (`restored`). Mismos permisos que editar. Solo se vuelven a vincular los
         *     procesos que siguen existiendo y que quien restaura puede ver (el resto se informa en
         *     `skippedProcessIds`). Los adjuntos no se restauran.
         */
        post: operations["restore_bitacora_version"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/clients": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Clientes de la organización (usuarios internos). */
        get: operations["list_clients"];
        put?: never;
        /** Crea un cliente (ADMIN). */
        post: operations["create_client"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/clients/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Un cliente (usuarios internos). */
        get: operations["get_client"];
        /** Edita un cliente (ADMIN). */
        put: operations["update_client"];
        post?: never;
        /** Borra un cliente (ADMIN). No se puede si tiene usuarios o actividades asociadas. */
        delete: operations["delete_client"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/clients/{id}/users": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Usuarios de un cliente (usuarios internos; solo lectura). */
        get: operations["list_client_users"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/files": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Sube un archivo. Queda `pending` hasta que se adjunte a un proceso, bitácora o paso
         *     de historial (enviando su `id`); los pendientes de más de 24 h se borran solos.
         */
        post: operations["upload"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/files/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Descarga un archivo. Autorización por el recurso padre; `CLIENT` solo accede a
         *     archivos de procesos compartidos con su cliente.
         */
        get: operations["download"];
        put?: never;
        post?: never;
        /** Borra un archivo pendiente propio (subido y aún no adjuntado). */
        delete: operations["delete_pending"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flow-executions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Ejecuciones de todos los flows que el usuario puede leer. La autorización está en la
         *     consulta y replica `can(Read, Flow)`: interno (no `CLIENT`) de la organización y proceso
         *     visible (ADMIN, proceso sin áreas, miembro de alguna de sus áreas o autor del proceso).
         */
        get: operations["list_all_executions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flow-executions/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["get_execution"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flow-executions/{id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["cancel_execution"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flow-executions/{id}/nodes/{node_id}/complete": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["complete_human_task"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_flows"];
        put?: never;
        post: operations["create_flow"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["get_flow"];
        put: operations["update_flow"];
        post?: never;
        delete: operations["delete_flow"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/activate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["activate_flow"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/deactivate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["deactivate_flow"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/diff": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["flows_diff_versions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/executions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_executions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/run": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["run_flow"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/versions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["flows_list_versions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/versions/{version}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["flows_get_version"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/versions/{version}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["flows_restore_version"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/{id}/webhook-token": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["create_webhook_token"];
        delete: operations["revoke_webhook_token"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/flows/cron-preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Valida una expresión cron y devuelve sus 3 próximas ejecuciones (no guarda nada). */
        post: operations["cron_preview"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/healthz": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["healthz"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Lista los historiales visibles (filtros: proceso, estado, dueño). */
        get: operations["list_historiales"];
        put?: never;
        /** Inicia el registro de ejecución de un proceso (estado `PENDING`). */
        post: operations["create_historial"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Detalle con pasos, comentarios y adjuntos. */
        get: operations["get_historial"];
        put?: never;
        post?: never;
        /** Borra un historial (ADMIN) con sus pasos, comentarios y adjuntos. */
        delete: operations["delete_historial"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/{id}/activity": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Línea de tiempo del historial: creación, transiciones, pasos, comentarios y adjuntos. */
        get: operations["historial_activity"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/{id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** `PENDING` | `IN_PROGRESS` → `CANCELLED`. */
        post: operations["cancel_historial"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/{id}/finish": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** `IN_PROGRESS` → `COMPLETED` (los pasos sin terminar quedan como están). */
        post: operations["finish_historial"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/{id}/start": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** `PENDING` → `IN_PROGRESS`. */
        post: operations["start_historial"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/steps/{step_id}/attachments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Adjunta archivos pendientes propios a un paso (EDITOR+ que vea el historial). */
        post: operations["attach_files"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/steps/{step_id}/comments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Comenta un paso (EDITOR+ que vea el historial; `CLIENT` nunca). */
        post: operations["add_comment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/steps/{step_id}/finish": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Paso `IN_PROGRESS` → `COMPLETED`. Si todos los pasos quedan terminados u omitidos,
         *     el historial pasa a `COMPLETED`.
         */
        post: operations["finish_step"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/steps/{step_id}/skip": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Paso `PENDING` | `IN_PROGRESS` → `SKIPPED`. */
        post: operations["skip_step"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/historial/steps/{step_id}/start": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Paso `PENDING` → `IN_PROGRESS` (inicia el historial si estaba `PENDING`). */
        post: operations["start_step"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/integrations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Proveedores y estado de vinculación del usuario actual (sin tokens). */
        get: operations["list_integrations"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/integrations/{provider}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /** Desvincula la cuenta del proveedor (revoca el token en el proveedor, mejor esfuerzo). */
        delete: operations["unlink"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/integrations/{provider}/callback": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Callback OAuth: valida state/usuario, intercambia el código y guarda los tokens cifrados.
         *     Siempre redirige a `/configuracion/integraciones` (`?connected=<provider>` o `?error=<código>`).
         */
        get: operations["callback"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/integrations/{provider}/connect": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Inicia la vinculación: redirige al proveedor (state + PKCE S256). */
        get: operations["connect"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/integrations/webhooks/github": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Push de GitHub (`X-Hub-Signature-256`, HMAC-SHA256 del cuerpo). */
        post: operations["webhook_github"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/integrations/webhooks/gitlab": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Push de GitLab (`X-Gitlab-Token`). */
        post: operations["webhook_gitlab"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/org-nodes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Organigrama completo (usuarios internos). */
        get: operations["list_nodes"];
        put?: never;
        /** Crea un nodo (ADMIN), al final de los hijos de su padre. */
        post: operations["create_node"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/org-nodes/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["get_node"];
        /** Edita nombre, cargo y usuario vinculado (ADMIN). */
        put: operations["update_node"];
        post?: never;
        /** Borra un nodo (ADMIN). Sus hijos pasan a su padre (al final), y cada movimiento queda trazado. */
        delete: operations["delete_node"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/org-nodes/{id}/move": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Mueve un nodo a otro padre y/o posición (ADMIN). Rechaza ciclos (400). */
        post: operations["move_node"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/org-nodes/subordinates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Un nodo (usuarios internos).
         *     Usuarios por debajo de quien consulta en el organigrama (recursivo, sin incluirse).
         *     Vacío si no está en el organigrama.
         */
        get: operations["list_subordinates"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/portal/processes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Procesos compartidos con mi cliente. */
        get: operations["portal_list_processes"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/portal/stream": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Actualizaciones en tiempo real (Server-Sent Events).
         * @description Eventos: `ready` (al conectar), `todo:upsert` (`{type, todo}`), `todo:delete` (`{type, id}`),
         *     `resync` (recargar la lista) y `ping` cada 15 s.
         *
         *     En cada evento y en cada `ping` se revalida al usuario (sesión vigente, activo, `CLIENT` y
         *     mismo cliente); si ya no lo es, el stream termina. Dura como mucho 1 h y cada usuario
         *     puede tener como mucho 5 abiertos (429).
         */
        get: operations["stream"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/portal/todos": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Actividades visibles para mi cliente (ventana: vencen entre hace 7 días y dentro de 30,
         *     completadas en los últimos 30 días, o abiertas sin fecha).
         */
        get: operations["portal_list_todos"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/portal/todos/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Una actividad visible para mi cliente. */
        get: operations["portal_get_todo"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Procesos visibles (lista plana con `parentId` y `position` para armar el árbol). */
        get: operations["procesos_list_processes"];
        put?: never;
        /** Crea un proceso (EDITOR+). Con `parentId`, el padre debe ser visible y editable. */
        post: operations["create_process"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Detalle de un proceso visible. */
        get: operations["get_process"];
        /** Edita el contenido. Antes de cambiar, guarda la instantánea completa como versión. */
        put: operations["update_process"];
        post?: never;
        /**
         * Borra un proceso y su subárbol (solo ADMIN). Cada proceso borrado queda en la
         *     línea de tiempo con su instantánea completa.
         */
        delete: operations["delete_process"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/activity": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Línea de tiempo del proceso (y opcionalmente de sus descendientes visibles). */
        get: operations["process_activity"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/move": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Mueve un proceso a otro padre y/o posición (trazado como `moved`). */
        post: operations["move_process"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/repo-binding": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Repositorio vinculado al proceso y estado de cada bloque de código. */
        get: operations["get_binding"];
        /**
         * Vincula (o cambia) el repositorio del proceso. Requiere cuenta del proveedor vinculada y
         *     acceso al repositorio (se verifica con la API del proveedor).
         */
        put: operations["put_binding"];
        post?: never;
        /** Desvincula el repositorio (elimina el webhook del proveedor, mejor esfuerzo). */
        delete: operations["delete_binding"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/repo-binding/commit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Sube el código guardado de un bloque al repositorio (concurrencia optimista con el último
         *     sha sincronizado: si el archivo cambió en el repo responde 409).
         */
        post: operations["commit_block"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/repo-binding/sync": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Sincroniza los bloques de código desde la rama del repositorio. Si cambia el contenido,
         *     guarda una versión del proceso y registra `synced`.
         */
        post: operations["sync_binding"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/repo-binding/webhook": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Crea (o recrea) el webhook de push en el proveedor con un secreto aleatorio nuevo
         *     (guardado cifrado; no se devuelve). Requiere `public_url` https.
         */
        post: operations["create_webhook"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/versions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Versiones anteriores de un proceso (usuarios internos). */
        get: operations["procesos_list_versions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/versions/{a}/diff/{b}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Diferencias por campo entre dos versiones (diff por líneas en los textos). */
        get: operations["procesos_diff_versions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/versions/{v}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Una versión (instantánea completa). `v` puede ser la versión vigente. */
        get: operations["procesos_get_version"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/{id}/versions/{v}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Restaura el contenido de una versión anterior como una versión nueva (`restored`).
         *     No cambia la jerarquía ni el orden, ni recupera adjuntos ya quitados.
         */
        post: operations["procesos_restore_version"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/processes/reorder": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Reordena hijos de un padre (trazado como `reordered`). */
        post: operations["reorder_processes"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/push/subscriptions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Registra (o renueva) la suscripción push de este navegador para el usuario actual. */
        post: operations["subscribe"];
        /** Elimina una suscripción propia (idempotente: 204 aunque no exista). */
        delete: operations["unsubscribe"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/push/vapid-public-key": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Clave pública VAPID del servidor. */
        get: operations["vapid_public_key"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/readyz": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["readyz"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/search": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Busca en todo lo que el usuario puede ver (máximo 20 resultados por tipo). */
        get: operations["search"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/tags": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Etiquetas de la organización (usuarios internos). */
        get: operations["list_tags"];
        put?: never;
        /** Crea una etiqueta (EDITOR+). */
        post: operations["create_tag"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/tags/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** Edita una etiqueta (ADMIN). */
        put: operations["update_tag"];
        post?: never;
        /** Borra una etiqueta (ADMIN). No se puede si está en uso. */
        delete: operations["delete_tag"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/todos": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Mis actividades (filtros por estado, vencimiento, etiqueta y proceso; paginadas). */
        get: operations["todos_list_todos"];
        put?: never;
        /** Crea una actividad completa. */
        post: operations["create_todo"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/todos/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Detalle de una actividad (dueño, superiores o ADMIN). */
        get: operations["todos_get_todo"];
        /** Reemplaza todos los campos de una actividad (solo el dueño). */
        put: operations["update_todo"];
        post?: never;
        /**
         * Elimina una actividad (solo el dueño). Si era la raíz de una serie, la siguiente
         *     ocurrencia pasa a ser la raíz (no se borran las ocurrencias).
         */
        delete: operations["delete_todo"];
        options?: never;
        head?: never;
        /** Cambia solo los campos enviados (solo el dueño). */
        patch: operations["patch_todo"];
        trace?: never;
    };
    "/api/todos/{id}/{action}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Transición de estado con motivo opcional: `start` | `pause` | `complete` | `reopen` | `cancel`.
         * @description - start: PENDING → IN_PROGRESS
         *     - pause: IN_PROGRESS → PENDING
         *     - complete: PENDING/IN_PROGRESS → COMPLETED (si es recurrente, crea la siguiente ocurrencia)
         *     - reopen: COMPLETED/CANCELLED → PENDING
         *     - cancel: PENDING/IN_PROGRESS → CANCELLED
         */
        post: operations["transition"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/todos/{id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Línea de tiempo de transiciones (dueño, superiores o ADMIN), de la más reciente a la más antigua. */
        get: operations["list_events"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/todos/{id}/start-historial": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Inicia un historial (ejecución paso a paso) del proceso vinculado a la actividad, con su
         *     título, y lo vincula. Solo el dueño; la actividad debe tener un proceso visible y estar
         *     `PENDING` (pasa a `IN_PROGRESS` con un evento `STARTED`) o `IN_PROGRESS`. Queda en la
         *     trazabilidad de la actividad (`historial_started`) y del historial (`created`).
         */
        post: operations["start_historial_from_todo"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/todos/counts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Conteo por estado de mis actividades, o con `?team=true` de las de mis subordinados en el
         *     organigrama (para el panel de inicio).
         */
        get: operations["todo_counts"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/todos/quick": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Alta rápida: solo título (y vencimiento opcional). */
        post: operations["quick_add"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/todos/team": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Actividades del equipo: subordinados de `rootUserId` en el organigrama, agrupadas por persona.
         *     Solo si quien consulta es la raíz, un superior suyo o ADMIN.
         */
        get: operations["team_todos"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/users": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_users"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/users/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["get_user"];
        put?: never;
        post?: never;
        delete: operations["delete_user"];
        options?: never;
        head?: never;
        patch: operations["update_user"];
        trace?: never;
    };
    "/api/users/invitations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_invitations"];
        put?: never;
        post: operations["create_invitation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/users/invitations/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete: operations["revoke_invitation"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/webhooks/flows/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["trigger_flow"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        AcceptInvitationRequest: {
            name: string;
            password: string;
        };
        /** @description Una entrada de `activity_log`. */
        ActivityItem: {
            /** @description `created` | `updated` | `moved` | `reordered` | `deleted` | `restored` | ... */
            action: string;
            actorId?: string | null;
            actorKind: components["schemas"]["ActorKind"];
            actorName?: string | null;
            after?: Record<string, never> | null;
            apiKeyId?: string | null;
            before?: Record<string, never> | null;
            /** @description RFC 3339 (UTC). */
            createdAt: string;
            entityId: string;
            entityType: string;
            /**
             * Format: int64
             * @description Id incremental (sirve de cursor).
             */
            id: number;
            reason?: string | null;
        };
        /** @description Página de entradas (más recientes primero). */
        ActivityPage: {
            items: components["schemas"]["ActivityItem"][];
            /**
             * Format: int64
             * @description Pasar como `cursor` para la página siguiente; `null` si no hay más.
             */
            nextCursor?: number | null;
        };
        /**
         * @description Quién hizo un cambio.
         * @enum {string}
         */
        ActorKind: "user" | "api_key" | "system";
        ActorRef: {
            id: string;
            name: string;
        };
        AddMember: {
            userId: string;
        };
        ApiKeyView: {
            createdAt: string;
            expiresAt?: string | null;
            id: string;
            lastUsedAt?: string | null;
            name: string;
            /** @description Parte pública de la clave (`kmk_xxxxxxxx`), para reconocerla. */
            prefix: string;
            revokedAt?: string | null;
            scopes: string[];
            userId: string;
            userName: string;
        };
        AreaInput: {
            description?: string | null;
            name: string;
        };
        AreaList: {
            items: components["schemas"]["AreaView"][];
        };
        AreaMember: {
            addedAt: string;
            email: string;
            name: string;
            role: components["schemas"]["UserRole"];
            userId: string;
        };
        AreaMemberList: {
            items: components["schemas"]["AreaMember"][];
        };
        AreaRef: {
            id: string;
            name: string;
        };
        AreaView: {
            createdAt: string;
            description?: string | null;
            id: string;
            /** Format: int64 */
            memberCount: number;
            name: string;
            /** Format: int64 */
            processCount: number;
            updatedAt: string;
        };
        AttachFiles: {
            fileIds: string[];
        };
        /** @description Adjunto tal como se expone en la API. */
        AttachmentView: {
            fileId: string;
            mimeType: string;
            originalName: string;
            /** Format: int64 */
            sizeBytes: number;
            /** @description URL de descarga (la autorización se verifica al descargar). */
            url: string;
        };
        /** @description Adjunto tal como queda en una instantánea de bitácora. */
        BitacoraAttachmentSnapshot: {
            /** @default  */
            fileId: string;
            /** @default  */
            mimeType: string;
            /** @default  */
            originalName: string;
            /**
             * Format: int64
             * @default 0
             */
            sizeBytes: number;
        };
        BitacoraDetail: {
            attachments: components["schemas"]["AttachmentView"][];
            authorId?: string | null;
            authorName?: string | null;
            /** @description Si puede borrarla (ADMIN). */
            canDelete: boolean;
            /** @description Si quien consulta puede editarla (autor EDITOR+ o ADMIN). */
            canEdit: boolean;
            /** @description Si puede restaurar una versión anterior (mismas reglas que editar). */
            canRestore: boolean;
            createdAt: string;
            description?: string | null;
            id: string;
            processes: components["schemas"]["LinkedProcess"][];
            title: string;
            updatedAt: string;
            /** Format: int32 */
            version: number;
            /** Format: int64 */
            versionsCount: number;
        };
        BitacoraPage: {
            items: components["schemas"]["BitacoraSummary"][];
            nextCursor?: string | null;
        };
        /** @description Resultado de restaurar una versión. */
        BitacoraRestoreResult: {
            bitacora: components["schemas"]["BitacoraDetail"];
            /**
             * Format: int32
             * @description Versión restaurada.
             */
            restoredFrom: number;
            /**
             * @description Procesos de esa versión que no se volvieron a vincular (ya no existen o quien
             *     restaura no puede verlos).
             */
            skippedProcessIds: string[];
        };
        /**
         * @description Estado completo de una bitácora: lo que se guarda en `bitacora_versions.data` y en
         *     `activity_log` (antes/después).
         */
        BitacoraSnapshot: {
            /** @default [] */
            attachments: components["schemas"]["BitacoraAttachmentSnapshot"][];
            /** @default null */
            authorId: string | null;
            /** @default null */
            description: string | null;
            /**
             * @description Procesos vinculados (ordenados por id).
             * @default []
             */
            processIds: string[];
            /** @default  */
            title: string;
            /**
             * Format: int32
             * @description Número de versión de este estado.
             * @default 0
             */
            version: number;
        };
        BitacoraSummary: {
            /** Format: int64 */
            attachmentCount: number;
            authorId?: string | null;
            authorName?: string | null;
            createdAt: string;
            id: string;
            processes: components["schemas"]["LinkedProcess"][];
            title: string;
            updatedAt: string;
            /** Format: int32 */
            version: number;
        };
        BitacoraVersionDetail: {
            createdAt: string;
            /** @description Instantánea: título, descripción, procesos y adjuntos de esa versión. */
            data: components["schemas"]["BitacoraSnapshot"];
            editedBy?: string | null;
            editedByName?: string | null;
            id: string;
            note?: string | null;
            /** Format: int32 */
            version: number;
        };
        BitacoraVersionSummary: {
            createdAt: string;
            editedBy?: string | null;
            editedByName?: string | null;
            id: string;
            note?: string | null;
            /** Format: int32 */
            version: number;
        };
        /** @description Estado de un bloque tras sincronizar. */
        BlockSync: {
            codeBlockId: string;
            error?: string | null;
            path?: string | null;
            /** @description `updated` | `unchanged` | `skipped` | `error` */
            status: string;
        };
        /** @description Un elemento cambiado: antes y después. */
        Changed: {
            after: unknown;
            before: unknown;
            id: string;
        };
        ChangePasswordRequest: {
            currentPassword: string;
            newPassword: string;
        };
        ClientInput: {
            description?: string | null;
            name: string;
        };
        ClientList: {
            items: components["schemas"]["ClientView"][];
        };
        ClientUser: {
            createdAt: string;
            disabled: boolean;
            email: string;
            id: string;
            name: string;
        };
        ClientUserList: {
            items: components["schemas"]["ClientUser"][];
        };
        ClientView: {
            createdAt: string;
            description?: string | null;
            id: string;
            name: string;
            /** Format: int64 */
            processCount: number;
            updatedAt: string;
            /** Format: int64 */
            userCount: number;
        };
        /**
         * @description Bloque de código en una creación/edición. Con `id` se actualiza un bloque existente
         *     del proceso; sin `id` se crea uno nuevo. Los bloques que no se envían se eliminan.
         */
        CodeBlockInput: {
            code?: string;
            description?: string | null;
            id?: string | null;
            language: string;
            /** @description Ruta relativa dentro del repositorio vinculado (sin `..` ni `/` inicial). */
            path?: string | null;
            /**
             * Format: int32
             * @description Por defecto, el índice en la lista.
             */
            position?: number | null;
        };
        /** @description Bloque de código tal como queda en una instantánea. */
        CodeBlockSnapshot: {
            /** @default  */
            code: string;
            /** @default null */
            description: string | null;
            /** @default  */
            id: string;
            /** @default  */
            language: string;
            /** @default null */
            path: string | null;
            /**
             * Format: int32
             * @default 0
             */
            position: number;
        };
        CodeBlockStatus: {
            error?: string | null;
            id: string;
            lastCommitSha?: string | null;
            lastSha?: string | null;
            path?: string | null;
            /** @description sha del archivo en la rama (si se consultó el proveedor). */
            remoteSha?: string | null;
            /** @description `true` si el archivo remoto difiere del último sincronizado; `null` si no se pudo saber. */
            stale?: boolean | null;
        };
        CodeBlockView: {
            code: string;
            description?: string | null;
            id: string;
            language: string;
            lastCommitSha?: string | null;
            /** @description SHA del archivo en el repositorio (lo mantiene la integración Git). */
            lastSha?: string | null;
            path?: string | null;
            /** Format: int32 */
            position: number;
        };
        /** @description Diferencias de una colección (nodos o aristas). */
        CollectionDiff: {
            added: unknown[];
            changed: components["schemas"]["Changed"][];
            removed: unknown[];
        };
        CommitDto: {
            codeBlockId: string;
            commitSha: string;
            sha: string;
        };
        CommitInput: {
            codeBlockId: string;
            /** @description Mensaje del commit (1–500 caracteres). */
            message: string;
        };
        CompleteHumanTask: {
            comment?: string | null;
            /** @description Datos que aporta la persona (máx. 64 KiB); quedan en `nodes.<id>.output`. */
            output?: unknown;
        };
        CreateBitacora: {
            description?: string | null;
            /** @description Archivos pendientes subidos por quien crea (`POST /api/files`). */
            fileIds?: string[];
            processIds?: string[];
            title: string;
        };
        /** @description Invitación recién creada. `token` y `url` se muestran UNA sola vez. */
        CreatedInvitation: {
            invitation: components["schemas"]["InvitationView"];
            token: string;
            /** @description `{public_url}/invite/{token}` */
            url: string;
        };
        /** @description Clave recién creada: `key` se muestra UNA sola vez. */
        CreatedKey: components["schemas"]["ApiKeyView"] & {
            /** @description Texto completo de la clave. No se puede volver a consultar. */
            key: string;
        };
        CreateFlow: {
            edges: Record<string, never>[];
            name: string;
            nodes: Record<string, never>[];
            note?: string | null;
            processId: string;
            /**
             * @description Disparadores: `{"type":"manual"}`, `{"type":"webhook"}` o
             *     `{"type":"cron","config":{"expression","timezone"}}` (máx. 10).
             */
            triggers?: components["schemas"]["Trigger"][] | null;
        };
        CreateHistorial: {
            notes?: string | null;
            processId: string;
            title: string;
        };
        CreateInvitationRequest: {
            /** @description Obligatorio si `role = CLIENT`. */
            clientId?: string | null;
            email: string;
            /**
             * Format: int64
             * @description Validez en horas (por defecto 72, máximo 720).
             */
            expiresInHours?: number | null;
            role: components["schemas"]["UserRole"];
        };
        CreateKeyRequest: {
            /**
             * Format: date-time
             * @description Caducidad (RFC 3339, en el futuro). Sin valor: no caduca.
             */
            expiresAt?: string | null;
            name: string;
            /** @description P. ej. `["read:processes", "write:bitacora"]`. */
            scopes: string[];
        };
        CreateOrgNode: {
            name: string;
            parentId?: string | null;
            title?: string | null;
            userId?: string | null;
        };
        CreateProcess: {
            areaIds?: string[];
            clientIds?: string[];
            codeBlocks?: components["schemas"]["CodeBlockInput"][];
            description?: string | null;
            /** @description Archivos pendientes subidos por quien crea. */
            fileIds?: string[];
            /** @description Padre (visible y editable); se agrega al final de sus hijos. */
            parentId?: string | null;
            steps?: components["schemas"]["ProcessStep"][];
            tagIds?: string[];
            title: string;
        };
        /** @description Configuración de un disparador cron. */
        CronConfig: {
            /**
             * @description Expresión de 5 campos (`min hora día mes día-semana`) o alias (`@daily`…).
             * @example 0 9 * * 1-5
             */
            expression: string;
            /**
             * @description Zona horaria IANA (por defecto `UTC`).
             * @example America/Lima
             */
            timezone?: string;
        };
        CronPreview: {
            /** @description Expresión normalizada. */
            expression: string;
            /** @description Las 3 próximas ejecuciones (RFC 3339, UTC). */
            nextRuns: string[];
            timezone: string;
        };
        /** @description Estado de un disparador cron. */
        CronSchedule: {
            expression: string;
            /** @description Última ocurrencia encolada. */
            lastScheduledFor?: string | null;
            /** @description Próxima ejecución programada (RFC 3339); `null` si el flow está desactivado. */
            nextRunAt?: string | null;
            timezone: string;
        };
        ErrorBody: {
            error: components["schemas"]["ErrorDetail"];
        };
        ErrorDetail: {
            code: string;
            message: string;
        };
        ExecutionCreated: {
            executionId: string;
        };
        ExecutionDetail: components["schemas"]["ExecutionSummary"] & {
            input?: unknown;
            /** @description Un registro por nodo e intento, en orden de ejecución. */
            nodes: components["schemas"]["NodeExecution"][];
            output?: unknown;
        };
        ExecutionList: {
            items: components["schemas"]["ExecutionSummary"][];
            nextCursor?: string | null;
        };
        /** @description Ejecución en la lista global, con el flow y el proceso. */
        ExecutionListItem: components["schemas"]["ExecutionSummary"] & {
            flowName: string;
            processId: string;
            processTitle: string;
        };
        ExecutionSummary: {
            /** Format: int32 */
            attempts: number;
            createdAt: string;
            error?: string | null;
            finishedAt?: string | null;
            flowId: string;
            /** Format: int32 */
            flowVersion: number;
            id: string;
            runAfter: string;
            /** @description Ocurrencia cron que la originó (solo `triggeredBy = cron`). */
            scheduledFor?: string | null;
            startedAt?: string | null;
            /** @description PENDING | RUNNING | WAITING_INPUT | COMPLETED | FAILED | CANCELLED */
            status: string;
            /** @description manual | api | webhook | cron */
            triggeredBy: string;
            triggeredByUser?: string | null;
        };
        /** @description Entrada del feed: qué pasó, sobre qué y quién (sin antes/después). */
        FeedItem: {
            action: string;
            actorId?: string | null;
            actorKind: components["schemas"]["ActorKind"];
            actorName?: string | null;
            /** @description RFC 3339 (UTC). */
            createdAt: string;
            entityId: string;
            /** @description Título actual de la entidad. */
            entityTitle?: string | null;
            /** @description `process` | `bitacora` | `todo` | `historial` */
            entityType: string;
            /** Format: int64 */
            id: number;
            reason?: string | null;
        };
        FeedPage: {
            items: components["schemas"]["FeedItem"][];
            /**
             * Format: int64
             * @description Pasar como `cursor` para la página siguiente; `null` si no hay más.
             */
            nextCursor?: number | null;
        };
        /** @description Un campo que cambió. */
        FieldChange: {
            field: string;
            /** @description Solo en campos de texto. */
            lines?: components["schemas"]["LineChange"][] | null;
            new: Record<string, never>;
            old: Record<string, never>;
        };
        /** @description Flow completo (nodos y aristas en formato `@xyflow/react`). */
        FlowDetail: components["schemas"]["FlowSummary"] & {
            createdBy?: string | null;
            /** @description Programación de los disparadores cron (vacío si no hay). */
            cronSchedules: components["schemas"]["CronSchedule"][];
            edges: Record<string, never>[];
            nodes: Record<string, never>[];
            triggers: components["schemas"]["Trigger"][];
            updatedBy?: string | null;
            versionNote?: string | null;
        };
        FlowDiff: {
            edges: components["schemas"]["CollectionDiff"];
            /** Format: int32 */
            from: number;
            nameChanged: boolean;
            nodes: components["schemas"]["CollectionDiff"];
            /** Format: int32 */
            to: number;
            triggersChanged: boolean;
        };
        FlowList: {
            items: components["schemas"]["FlowSummary"][];
            nextCursor?: string | null;
        };
        /** @description Flow en listados. */
        FlowSummary: {
            active: boolean;
            createdAt: string;
            /** @description Tiene token de webhook configurado (el token nunca se devuelve). */
            hasWebhook: boolean;
            id: string;
            name: string;
            processId: string;
            updatedAt: string;
            /** Format: int32 */
            version: number;
        };
        GlobalExecutionList: {
            items: components["schemas"]["ExecutionListItem"][];
            nextCursor?: string | null;
        };
        Health: {
            status: string;
            version: string;
        };
        HistorialDetail: components["schemas"]["HistorialSummary"] & {
            /** @description Si puede comentar y adjuntar en los pasos. */
            canComment: boolean;
            /** @description Si puede borrarlo (ADMIN). */
            canDelete: boolean;
            /**
             * @description Si quien consulta puede iniciar/terminar/cancelar y avanzar pasos (dueño, su
             *     superior en el organigrama o ADMIN; siempre EDITOR+).
             */
            canExecute: boolean;
            notes?: string | null;
            steps: components["schemas"]["HistorialStep"][];
        };
        HistorialPage: {
            items: components["schemas"]["HistorialSummary"][];
            nextCursor?: string | null;
        };
        /**
         * @description Estado de un historial.
         * @enum {string}
         */
        HistorialStatus: "PENDING" | "IN_PROGRESS" | "COMPLETED" | "CANCELLED";
        HistorialStep: {
            attachments: components["schemas"]["AttachmentView"][];
            comments: components["schemas"]["StepComment"][];
            finishedAt?: string | null;
            id: string;
            notes?: string | null;
            /** Format: int32 */
            position: number;
            processId: string;
            processTitle: string;
            startedAt?: string | null;
            status: components["schemas"]["HistorialStepStatus"];
        };
        /**
         * @description Estado de un paso de un historial.
         * @enum {string}
         */
        HistorialStepStatus: "PENDING" | "IN_PROGRESS" | "COMPLETED" | "SKIPPED";
        HistorialSummary: {
            createdAt: string;
            finishedAt?: string | null;
            id: string;
            ownerId?: string | null;
            ownerName?: string | null;
            processId: string;
            processTitle: string;
            /** Format: int32 */
            processVersion?: number | null;
            startedAt?: string | null;
            status: components["schemas"]["HistorialStatus"];
            /** Format: int64 */
            stepsDone: number;
            /** Format: int64 */
            stepsTotal: number;
            title: string;
        };
        IntegrationStatus: {
            /** @description ¿El servidor tiene client id/secret para este proveedor? */
            configured: boolean;
            connected: boolean;
            connectedAt?: string | null;
            /** @description Expiración del token de acceso (RFC 3339), si expira. */
            expiresAt?: string | null;
            provider: components["schemas"]["ProviderKind"];
            providerAccountId?: string | null;
            scope?: string | null;
        };
        /** @description Datos públicos de una invitación válida. */
        InvitationInfo: {
            clientName?: string | null;
            email: string;
            expiresAt: string;
            organizationName: string;
            role: components["schemas"]["UserRole"];
        };
        /**
         * @description Estado de una invitación.
         * @enum {string}
         */
        InvitationStatus: "pending" | "accepted" | "expired";
        InvitationView: {
            acceptedAt?: string | null;
            clientId?: string | null;
            createdAt: string;
            email: string;
            expiresAt: string;
            id: string;
            invitedBy?: string | null;
            role: components["schemas"]["UserRole"];
            status: components["schemas"]["InvitationStatus"];
        };
        LineChange: {
            tag: components["schemas"]["LineTag"];
            value: string;
        };
        /**
         * @description Tipo de línea en un diff de texto.
         * @enum {string}
         */
        LineTag: "equal" | "delete" | "insert";
        LinkedProcess: {
            id: string;
            title: string;
        };
        LoginRequest: {
            email: string;
            password: string;
        };
        /** @description Perfil del usuario autenticado. */
        MeResponse: {
            areas: components["schemas"]["AreaRef"][];
            /** @description `session` | `api_key` */
            authMethod: string;
            clientId?: string | null;
            /** @description Token para la cabecera `X-CSRF-Token` (solo con sesión de navegador). */
            csrfToken?: string | null;
            email: string;
            id: string;
            name: string;
            orgId: string;
            role: components["schemas"]["UserRole"];
            /** @description Scopes de la API key (solo con `api_key`). */
            scopes?: string[] | null;
        };
        MoveOrgNode: {
            /** @description Nuevo padre (`null` = raíz). */
            parentId?: string | null;
            /**
             * Format: int32
             * @description Posición entre los hermanos (por defecto, al final).
             */
            position?: number | null;
        };
        MoveProcess: {
            /** @description Nuevo padre (`null` = raíz). */
            parentId?: string | null;
            /**
             * Format: int32
             * @description Posición entre los hermanos (por defecto, al final).
             */
            position?: number | null;
        };
        MoveResult: {
            id: string;
            parentId?: string | null;
            /** Format: int32 */
            position: number;
        };
        NamedRef: {
            id: string;
            name: string;
        };
        NewComment: {
            content: string;
        };
        NodeExecution: {
            /** Format: int32 */
            attempt: number;
            completedBy?: string | null;
            error?: string | null;
            finishedAt?: string | null;
            id: string;
            input?: unknown;
            nodeId: string;
            nodeType: string;
            output?: unknown;
            startedAt?: string | null;
            /** @description PENDING | RUNNING | COMPLETED | FAILED | SKIPPED | WAITING_INPUT */
            status: string;
        };
        OrgNodeList: {
            /** @description Lista plana ordenada por padre y posición (el árbol se arma con `parentId`). */
            items: components["schemas"]["OrgNodeView"][];
        };
        OrgNodeView: {
            createdAt: string;
            id: string;
            name: string;
            parentId?: string | null;
            /** Format: int32 */
            position: number;
            /** @description Puesto o cargo. */
            title?: string | null;
            updatedAt: string;
            userId?: string | null;
            userName?: string | null;
        };
        PortalProcess: {
            description?: string | null;
            id: string;
            title: string;
        };
        /** @description Vista de una actividad para el portal (campos mínimos). */
        PortalTodo: {
            /** Format: date-time */
            completedAt?: string | null;
            description?: string | null;
            /** Format: date-time */
            dueAt?: string | null;
            id: string;
            /** @description Título del proceso vinculado, solo si ese proceso está compartido con el cliente. */
            processTitle?: string | null;
            status: components["schemas"]["TodoStatus"];
            title: string;
        };
        /** @description Detalle de un proceso. */
        ProcessDetail: {
            /** @description Vacío para `CLIENT`. */
            areas: components["schemas"]["NamedRef"][];
            attachments: components["schemas"]["AttachmentView"][];
            /** @description Ancestros visibles, de la raíz al padre. */
            breadcrumbs: components["schemas"]["ProcessRef"][];
            /** @description Si quien consulta puede borrarlo (ADMIN). */
            canDelete: boolean;
            /** @description Si quien consulta puede editarlo. */
            canEdit: boolean;
            /** @description Hijos visibles, en orden. */
            children: components["schemas"]["ProcessRef"][];
            /** @description Para `CLIENT`, solo su propio cliente. */
            clients: components["schemas"]["NamedRef"][];
            /** @description Vacío para `CLIENT`. */
            codeBlocks: components["schemas"]["CodeBlockView"][];
            createdAt: string;
            createdBy?: string | null;
            /** @description Markdown. */
            description?: string | null;
            id: string;
            /** @description `null` en la raíz o si el padre no es visible. */
            parentId?: string | null;
            /** Format: int32 */
            position: number;
            steps: components["schemas"]["ProcessStep"][];
            tags: components["schemas"]["TagRef"][];
            title: string;
            updatedAt: string;
            updatedBy?: string | null;
            /** Format: int32 */
            version: number;
        };
        ProcessList: {
            /** @description Ordenados por padre y posición. */
            items: components["schemas"]["ProcessListItem"][];
            /** @description `true` si la organización tiene más procesos de los que se devuelven (máx. 5000). */
            truncated: boolean;
        };
        /** @description Proceso en la lista plana (el árbol se arma con `parentId` + `position`). */
        ProcessListItem: {
            areaIds: string[];
            clientIds: string[];
            id: string;
            /** @description `null` en la raíz o si el padre no es visible para quien consulta. */
            parentId?: string | null;
            /** Format: int32 */
            position: number;
            tagIds: string[];
            title: string;
            updatedAt: string;
            /** Format: int32 */
            version: number;
        };
        ProcessRef: {
            id: string;
            /** Format: int32 */
            position: number;
            title: string;
        };
        /**
         * @description Estado completo de un proceso (contenido + jerarquía + relaciones).
         *     Es lo que se guarda en `process_versions.data` y en `activity_log` al borrar.
         */
        ProcessSnapshot: {
            /** @default [] */
            areaIds: string[];
            /** @default [] */
            attachmentFileIds: string[];
            /** @default [] */
            clientIds: string[];
            /** @default [] */
            codeBlocks: components["schemas"]["CodeBlockSnapshot"][];
            /** @default null */
            description: string | null;
            /** @default null */
            parentId: string | null;
            /**
             * Format: int32
             * @default 0
             */
            position: number;
            /** @default [] */
            steps: components["schemas"]["ProcessStep"][];
            /** @default [] */
            tagIds: string[];
            /** @default  */
            title: string;
        };
        /** @description Un paso del proceso. */
        ProcessStep: {
            /** @description Markdown. */
            description?: string | null;
            /** @description Criterio de "terminado". */
            doneCriteria?: string | null;
            /** @description Identificador estable del paso dentro del proceso (lo genera el cliente). */
            id: string;
            inputs?: string[];
            kind: components["schemas"]["StepKind"];
            outputs?: string[];
            /** @description Rol o puesto responsable (texto libre, p. ej. "Contabilidad"). */
            responsibleRole?: string | null;
            /** @description Usuario responsable (de la misma organización). */
            responsibleUserId?: string | null;
            title: string;
        };
        ProcessVersionDetail: {
            createdAt?: string | null;
            current: boolean;
            data: components["schemas"]["ProcessSnapshot"];
            editedBy?: string | null;
            note?: string | null;
            /** Format: int32 */
            version: number;
        };
        ProcessVersionSummary: {
            createdAt: string;
            editedBy?: string | null;
            editedByName?: string | null;
            note?: string | null;
            /** Format: int32 */
            version: number;
        };
        /**
         * @description Proveedor Git soportado.
         * @enum {string}
         */
        ProviderKind: "github" | "gitlab";
        QuickAddInput: {
            /** Format: date-time */
            dueAt?: string | null;
            title: string;
        };
        RegisterRequest: {
            email: string;
            name: string;
            password: string;
        };
        ReorderProcesses: {
            /**
             * @description Nuevo orden. Deben ser hijos de ese padre y editables; los hijos no incluidos
             *     conservan su lugar.
             */
            orderedIds: string[];
            /** @description Padre cuyos hijos se reordenan (`null` = raíz). */
            parentId?: string | null;
        };
        ReorderResult: {
            items: components["schemas"]["MoveResult"][];
            parentId?: string | null;
        };
        RepoBindingDto: {
            basePath: string;
            baseUrl?: string | null;
            codeBlocks: components["schemas"]["CodeBlockStatus"][];
            createdBy?: string | null;
            defaultBranch: string;
            id: string;
            processId: string;
            provider: components["schemas"]["ProviderKind"];
            /** @description ¿Se consultó el proveedor para calcular `stale`? */
            remoteChecked: boolean;
            repoFullName: string;
            webhookActive: boolean;
            webhookId?: string | null;
        };
        RepoBindingInput: {
            /** @description Carpeta base relativa a la raíz del repo (sin `..` ni `/` inicial). */
            basePath?: string | null;
            /** @description Debe coincidir con el servidor configurado del proveedor (no se aceptan otros hosts). */
            baseUrl?: string | null;
            /** @description Rama a sincronizar. Por defecto, la rama por defecto del repositorio. */
            defaultBranch?: string | null;
            provider: components["schemas"]["ProviderKind"];
            /** @description `dueño/repositorio` (GitLab: `grupo/subgrupo/proyecto`). */
            repoFullName: string;
        };
        RestoreRequest: {
            note?: string | null;
        };
        RunRequest: {
            /** @description Entrada de la ejecución (máx. 1 MiB). */
            input?: unknown;
        };
        /** @description Scope que quien consulta puede conceder a una API key. */
        ScopeOption: {
            label: string;
            /** @description `true` en los scopes `read:*`. */
            readOnly: boolean;
            /** @description Identificador (`read:processes`, ...). */
            scope: string;
        };
        SearchHit: {
            href: string;
            id: string;
            /** Format: double */
            score: number;
            /** @description Fragmento HTML seguro (texto escapado; coincidencias en `<mark>`). */
            snippet?: string | null;
            title: string;
            /** @description process | bitacora | todo | client */
            type: string;
        };
        SearchResults: {
            results: components["schemas"]["SearchHit"][];
        };
        /** @description Cuerpo opcional de `start-historial`. */
        StartHistorialInput: {
            /** @description Notas iniciales del historial. */
            notes?: string | null;
        };
        /** @description Resultado de iniciar un historial desde una actividad. */
        StartHistorialResult: {
            /** @description Id del historial creado (`GET /api/historial/{id}`). */
            historialId: string;
            todo: components["schemas"]["TodoView"];
        };
        StepComment: {
            authorId?: string | null;
            authorName?: string | null;
            content: string;
            createdAt: string;
            id: string;
        };
        /**
         * @description Tipo de paso.
         * @enum {string}
         */
        StepKind: "manual" | "review" | "approval" | "automated" | "note";
        /** @description Cuerpo opcional de las transiciones de un paso. */
        StepTransition: {
            /** @description Nota del paso (motivo al omitir, resultado al terminar). */
            notes?: string | null;
        };
        /** @description Usuario por debajo de quien consulta en el organigrama. */
        Subordinate: {
            email: string;
            name: string;
            role: components["schemas"]["UserRole"];
            /** @description Puesto (título del nodo del organigrama). */
            title?: string | null;
            userId: string;
        };
        SubordinateList: {
            /** @description Ordenados por nombre. Sin usuarios desactivados. */
            items: components["schemas"]["Subordinate"][];
        };
        SubscriptionCreated: {
            id: string;
        };
        /** @description Lo que devuelve `PushSubscription.toJSON()` en el navegador (más el user agent). */
        SubscriptionInput: {
            endpoint: string;
            /**
             * Format: int64
             * @description Ignorado (lo envía `toJSON()`).
             */
            expirationTime?: number | null;
            keys: components["schemas"]["SubscriptionKeys"];
            userAgent?: string | null;
        };
        SubscriptionKeys: {
            auth: string;
            p256dh: string;
        };
        SyncOutcome: {
            blocks: components["schemas"]["BlockSync"][];
            /** @description ¿Cambió el contenido de algún bloque? (nueva versión del proceso) */
            changed: boolean;
            commitSha?: string | null;
            /**
             * Format: int32
             * @description Versión del proceso tras la sincronización.
             */
            version: number;
        };
        TagInput: {
            /** @description `#RRGGBB` (por defecto `#c2664a`). */
            color?: string | null;
            name: string;
        };
        TagList: {
            items: components["schemas"]["TagView"][];
        };
        TagRef: {
            color: string;
            id: string;
            name: string;
        };
        TagView: {
            color: string;
            id: string;
            name: string;
            /** Format: int64 */
            processCount: number;
            /** Format: int64 */
            todoCount: number;
        };
        TeamGroup: {
            todos: components["schemas"]["TodoView"][];
            userId: string;
            userName: string;
        };
        /** @description Entrada de la línea de tiempo. */
        TimelineEntry: {
            action: string;
            actorId?: string | null;
            actorKind: components["schemas"]["ActorKind"];
            actorName?: string | null;
            after?: unknown;
            before?: unknown;
            createdAt: string;
            /** Format: int64 */
            id: number;
            reason?: string | null;
        };
        TimelinePage: {
            items: components["schemas"]["TimelineEntry"][];
            /** @description Pasar como `cursor` para la página siguiente (más antigua). `null` si no hay más. */
            nextCursor?: string | null;
        };
        /** @description Conteo de mis actividades (o las de mi equipo) por estado. */
        TodoCounts: {
            /** Format: int64 */
            cancelled: number;
            /** Format: int64 */
            completed: number;
            /** Format: int64 */
            inProgress: number;
            /**
             * Format: int64
             * @description Pendientes o en curso con vencimiento pasado.
             */
            overdue: number;
            /** Format: int64 */
            pending: number;
            /** Format: int64 */
            total: number;
        };
        /**
         * @description Tipo de evento de la línea de tiempo de una actividad.
         * @enum {string}
         */
        TodoEventType: "CREATED" | "STARTED" | "PAUSED" | "COMPLETED" | "REOPENED" | "CANCELLED";
        TodoEventView: {
            actor?: components["schemas"]["ActorRef"] | null;
            /** Format: date-time */
            createdAt: string;
            id: string;
            reason?: string | null;
            type: components["schemas"]["TodoEventType"];
        };
        /** @description Creación o reemplazo completo (PUT). */
        TodoInput: {
            /** Format: date-time */
            alarmAt?: string | null;
            clientId?: string | null;
            description?: string | null;
            /** Format: date-time */
            dueAt?: string | null;
            priority?: components["schemas"]["TodoPriority"] | null;
            processId?: string | null;
            rrule?: string | null;
            /** Format: date-time */
            rruleUntil?: string | null;
            tagIds?: string[];
            title: string;
            visibleToClient?: boolean;
        };
        TodoPage: {
            items: components["schemas"]["TodoView"][];
            /** @description Cursor para la página siguiente (`?cursor=`), si hay más. */
            nextCursor?: string | null;
        };
        /** @description Cambio parcial: un campo ausente no cambia; `null` lo borra. */
        TodoPatch: {
            /** Format: date-time */
            alarmAt?: string | null;
            clientId?: string | null;
            description?: string | null;
            /** Format: date-time */
            dueAt?: string | null;
            priority?: components["schemas"]["TodoPriority"] | null;
            processId?: string | null;
            rrule?: string | null;
            /** Format: date-time */
            rruleUntil?: string | null;
            tagIds?: string[] | null;
            title?: string | null;
            visibleToClient?: boolean | null;
        };
        /**
         * Format: int32
         * @description 0 (normal), 1 (media), 2 (alta)
         * @enum {integer}
         */
        TodoPriority: 0 | 1 | 2;
        /**
         * @description Estado de una actividad.
         * @enum {string}
         */
        TodoStatus: "PENDING" | "IN_PROGRESS" | "COMPLETED" | "CANCELLED";
        /** @description Actividad tal como la ve un usuario interno. */
        TodoView: {
            /** Format: date-time */
            alarmAt?: string | null;
            /** Format: date-time */
            alarmSentAt?: string | null;
            /** @description Si quien consulta puede editarla o borrarla (solo el dueño). */
            canEdit: boolean;
            /** @description Si puede cambiar su estado (`start`, `complete`, ...; solo el dueño). */
            canTransition: boolean;
            clientId?: string | null;
            clientName?: string | null;
            /** Format: date-time */
            completedAt?: string | null;
            /** Format: date-time */
            createdAt: string;
            description?: string | null;
            /** Format: date-time */
            dueAt?: string | null;
            /**
             * @description Historial (ejecución del proceso) iniciado desde esta actividad, si quien consulta
             *     puede verlo.
             */
            historialId?: string | null;
            historialStatus?: components["schemas"]["HistorialStatus"] | null;
            id: string;
            ownerId: string;
            ownerName: string;
            /** @description Raíz de la serie si es una ocurrencia de una actividad recurrente. */
            parentTodoId?: string | null;
            priority: components["schemas"]["TodoPriority"];
            /** @description Solo si quien consulta puede ver el proceso. */
            processId?: string | null;
            processTitle?: string | null;
            /** @description Regla RFC 5545 (`FREQ=WEEKLY;BYDAY=MO`). */
            rrule?: string | null;
            /** Format: date-time */
            rruleUntil?: string | null;
            status: components["schemas"]["TodoStatus"];
            tags: components["schemas"]["TagRef"][];
            title: string;
            /** Format: date-time */
            updatedAt: string;
            visibleToClient: boolean;
        };
        TransitionInput: {
            /** @description Motivo opcional (máx. 1000 caracteres); queda en la línea de tiempo. */
            reason?: string | null;
        };
        TransitionResult: {
            nextOccurrence?: components["schemas"]["TodoView"] | null;
            todo: components["schemas"]["TodoView"];
        };
        /**
         * @description Disparador declarado del flow (formato estricto; campos desconocidos = error).
         *
         *     - `{"type": "manual"}`: ejecución manual (`POST /flows/{id}/run`). Informativo: la
         *       ejecución manual siempre está disponible para quien puede ejecutar el flow.
         *     - `{"type": "webhook"}`: informativo; el webhook se habilita con su propio token.
         *     - `{"type": "cron", "config": {"expression", "timezone"}}`: el planificador encola una
         *       ejecución en cada ocurrencia mientras el flow está activo (ver `cron` y
         *       `jobs::flow_scheduler`).
         */
        Trigger: {
            /** @enum {string} */
            type: "manual";
        } | {
            /** @enum {string} */
            type: "webhook";
        } | {
            config: components["schemas"]["CronConfig"];
            /** @enum {string} */
            type: "cron";
        };
        UnsubscribeInput: {
            endpoint: string;
        };
        UpdateBitacora: {
            /** @description Archivos pendientes propios a adjuntar. */
            addFileIds?: string[];
            /** @description Cadena vacía para quitar la descripción. */
            description?: string | null;
            /** @description Nota de la versión (motivo del cambio). */
            note?: string | null;
            /** @description Reemplaza los procesos vinculados. */
            processIds?: string[] | null;
            /** @description Adjuntos a quitar (se borran). */
            removeFileIds?: string[];
            title?: string | null;
        };
        UpdateFlow: {
            edges: Record<string, never>[];
            /**
             * Format: int32
             * @description Si se indica y no coincide con la versión actual, responde 409 (edición concurrente).
             */
            expectedVersion?: number | null;
            name: string;
            nodes: Record<string, never>[];
            /** @description Nota del cambio (queda en el historial de versiones). */
            note?: string | null;
            /**
             * @description Disparadores: `{"type":"manual"}`, `{"type":"webhook"}` o
             *     `{"type":"cron","config":{"expression","timezone"}}` (máx. 10).
             */
            triggers?: components["schemas"]["Trigger"][] | null;
        };
        /** @description Edición completa de los datos del nodo (`userId: null` desvincula al usuario). */
        UpdateOrgNode: {
            name: string;
            title?: string | null;
            userId?: string | null;
        };
        /** @description Edición parcial: los campos ausentes no cambian. `description: ""` la borra. */
        UpdateProcess: {
            areaIds?: string[] | null;
            attachFileIds?: string[];
            clientIds?: string[] | null;
            /** @description Lista completa de bloques (reemplaza la actual). */
            codeBlocks?: components["schemas"]["CodeBlockInput"][] | null;
            description?: string | null;
            detachFileIds?: string[];
            /**
             * Format: int32
             * @description Si se envía y no coincide con la versión actual → 409 (edición concurrente).
             */
            expectedVersion?: number | null;
            /** @description Motivo del cambio (queda en la versión y en la línea de tiempo). */
            note?: string | null;
            steps?: components["schemas"]["ProcessStep"][] | null;
            tagIds?: string[] | null;
            title?: string | null;
        };
        UpdateUserRequest: {
            /** @description Solo ADMIN. Obligatorio si el rol resultante es `CLIENT`; se ignora en otro caso. */
            clientId?: string | null;
            /** @description Solo ADMIN. `true` desactiva la cuenta (y cierra sus sesiones). */
            disabled?: boolean | null;
            name?: string | null;
            role?: components["schemas"]["UserRole"] | null;
        };
        UploadedFile: {
            id: string;
            mimeType: string;
            originalName: string;
            /** Format: int64 */
            sizeBytes: number;
        };
        /** @description Formulario de subida (solo para la documentación OpenAPI). */
        UploadForm: {
            /**
             * Format: binary
             * @description Contenido del archivo. Tipos permitidos: png, jpeg, webp, gif, pdf, zip, svg,
             *     txt, md, csv, json, sql (detectados por contenido).
             */
            file: string;
        };
        UserPage: {
            items: components["schemas"]["UserView"][];
            nextCursor?: string | null;
        };
        /**
         * @description Rol de un usuario (ver `kimeku_authz::Role`).
         * @enum {string}
         */
        UserRole: "ADMIN" | "EDITOR" | "VIEWER" | "CLIENT";
        /** @description Usuario tal como lo expone la API (sin secretos). */
        UserView: {
            areaIds: string[];
            clientId?: string | null;
            createdAt: string;
            disabledAt?: string | null;
            email: string;
            id: string;
            /** @description Cuenta de servicio (sin login; solo API keys). */
            isService: boolean;
            lastLoginAt?: string | null;
            name: string;
            role: components["schemas"]["UserRole"];
        };
        VapidPublicKey: {
            /** @description `false` si el servidor no tiene VAPID configurado (no hay alarmas push). */
            enabled: boolean;
            /** @description Clave pública VAPID (base64url) para `pushManager.subscribe({applicationServerKey})`. */
            publicKey?: string | null;
        };
        VersionDetail: components["schemas"]["VersionSummary"] & {
            edges: Record<string, never>[];
            nodes: Record<string, never>[];
            triggers: Record<string, never>[];
        };
        VersionDiff: {
            changes: components["schemas"]["FieldChange"][];
            /** Format: int32 */
            from: number;
            /** Format: int32 */
            to: number;
        };
        VersionList: {
            /**
             * Format: int32
             * @description Versión vigente (no está en `items`; se consulta igual con `/versions/{v}`).
             */
            currentVersion: number;
            /** @description Versiones anteriores, de la más reciente a la más antigua. */
            items: components["schemas"]["ProcessVersionSummary"][];
        };
        VersionSummary: {
            createdAt: string;
            /** @description Es la versión vigente. */
            current: boolean;
            editedBy?: string | null;
            name: string;
            note?: string | null;
            /** Format: int32 */
            version: number;
        };
        WebhookDto: {
            active: boolean;
            callbackUrl: string;
            webhookId: string;
        };
        WebhookToken: {
            /** @description Cabecera en la que se debe enviar el token. */
            header: string;
            /** @description Se muestra **una sola vez**; en la BD solo queda su SHA-256. */
            token: string;
            url: string;
        };
    };
    responses: never;
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    list_activity: {
        parameters: {
            query?: {
                actorId?: string;
                /** @description `nextCursor` de la página anterior. */
                cursor?: number;
                entityId?: string;
                /** @description `process`, `area`, `client`, `tag`, `org_node`, ... */
                entityType?: string;
                /** @description Desde (incluida), RFC 3339. */
                from?: string;
                /** @description Por defecto 50, máximo 200. */
                limit?: number;
                /** @description Hasta (excluida), RFC 3339. */
                to?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ActivityPage"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    activity_feed: {
        parameters: {
            query?: {
                /** @description `nextCursor` de la página anterior. */
                cursor?: number;
                /** @description Por defecto 50, máximo 200. */
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FeedPage"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_keys: {
        parameters: {
            query?: {
                /** @description Solo ADMIN: todas las claves de la organización. */
                all?: boolean;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiKeyView"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_key: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateKeyRequest"];
            };
        };
        responses: {
            /** @description Creada; `key` se muestra una sola vez */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CreatedKey"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Sin permiso, o autenticado con una API key */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    revoke_key: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id de la API key */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Revocada */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_areas: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AreaList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_area: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AreaInput"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AreaView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_area: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AreaView"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_area: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AreaInput"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AreaView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_area: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_members: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AreaMemberList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    add_member: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AddMember"];
            };
        };
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    remove_member: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
                user_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_invitation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Token de la invitación */
                token: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["InvitationInfo"];
                };
            };
            /** @description No existe, caducó, ya se usó o quien invitó ya no es ADMIN */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Demasiadas peticiones desde esta IP (Retry-After) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    accept_invitation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Token de la invitación */
                token: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AcceptInvitationRequest"];
            };
        };
        responses: {
            /** @description Cuenta creada y sesión iniciada */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MeResponse"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description No existe, caducó, ya se usó o quien invitó ya no es ADMIN */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Ya existe una cuenta con ese email */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Demasiadas peticiones desde esta IP (Retry-After) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Servidor ocupado calculando contraseñas (Retry-After) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    login: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LoginRequest"];
            };
        };
        responses: {
            /** @description Sesión iniciada (cookie `kimeku_session`) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MeResponse"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Credenciales inválidas */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Demasiados intentos (cabecera Retry-After) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Servidor ocupado calculando contraseñas (Retry-After) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    logout: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Sesión cerrada (borra la cookie) */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Falta X-CSRF-Token */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    me: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MeResponse"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    change_password: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ChangePasswordRequest"];
            };
        };
        responses: {
            /** @description Contraseña cambiada; se cierran las demás sesiones */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Con API key o sin CSRF */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Servidor ocupado calculando contraseñas (Retry-After) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    register: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RegisterRequest"];
            };
        };
        responses: {
            /** @description Cuenta VIEWER creada y sesión iniciada */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MeResponse"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Registro abierto deshabilitado */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Servidor ocupado calculando contraseñas (Retry-After) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    grantable_scopes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScopeOption"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_bitacoras: {
        parameters: {
            query?: {
                /** @description Solo las de este autor. */
                authorId?: string;
                /** @description `nextCursor` de la página anterior. */
                cursor?: string;
                /** @description Máximo de resultados (por defecto 50, máximo 200). */
                limit?: number;
                /** @description Solo las vinculadas a este proceso. */
                processId?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BitacoraPage"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    create_bitacora: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateBitacora"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BitacoraDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    get_bitacora: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BitacoraDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    delete_bitacora: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    update_bitacora: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["UpdateBitacora"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BitacoraDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description No es el autor ni ADMIN */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    bitacora_activity: {
        parameters: {
            query?: {
                /** @description `nextCursor` de la página anterior. */
                cursor?: string;
                /** @description Máximo de entradas (por defecto 50, máximo 200). */
                limit?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TimelinePage"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    bitacora_list_versions: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BitacoraVersionSummary"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    diff_bitacora_versions: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Versión de origen (número o `current`) */
                a: string;
                /** @description Versión de destino (número o `current`) */
                b: string;
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VersionDiff"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    bitacora_get_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
                version: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BitacoraVersionDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    restore_bitacora_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
                version: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BitacoraRestoreResult"];
                };
            };
            /** @description Es la versión vigente */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description No es el autor ni ADMIN */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_clients: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ClientList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_client: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ClientInput"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ClientView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_client: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ClientView"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_client: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ClientInput"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ClientView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_client: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_client_users: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ClientUserList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    upload: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "multipart/form-data": components["schemas"]["UploadForm"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["UploadedFile"];
                };
            };
            /** @description Formulario no válido o archivo vacío */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Supera max_upload_mb */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Tipo no permitido */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Demasiados archivos pendientes (máx. 100 o 1 GiB por usuario) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    download: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del archivo */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Contenido del archivo */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/octet-stream": unknown;
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description No existe o no es visible */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    delete_pending: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del archivo */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description No existe o no es un pendiente propio */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Ya está adjunto */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_all_executions: {
        parameters: {
            query?: {
                cursor?: string;
                flowId?: string;
                /** @description 1-200 (por defecto 50). */
                limit?: number;
                processId?: string;
                /** @description PENDING | RUNNING | WAITING_INPUT | COMPLETED | FAILED | CANCELLED */
                status?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GlobalExecutionList"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    get_execution: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id de la ejecución */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    cancel_execution: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id de la ejecución */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionSummary"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    complete_human_task: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id de la ejecución */
                id: string;
                /** @description Id del nodo human_task */
                node_id: string;
            };
            cookie?: never;
        };
        requestBody?: {
            content: {
                "application/json": components["schemas"]["CompleteHumanTask"] | null;
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionSummary"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_flows: {
        parameters: {
            query?: {
                cursor?: string;
                /** @description 1-200 (por defecto 50). */
                limit?: number;
                /** @description Filtra por proceso. */
                processId?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    create_flow: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateFlow"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    get_flow: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    update_flow: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["UpdateFlow"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    delete_flow: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    activate_flow: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    deactivate_flow: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    flows_diff_versions: {
        parameters: {
            query: {
                /** @description Versión de origen. */
                from: number;
                /** @description Versión de destino (por defecto, la actual). */
                to?: number;
            };
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowDiff"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_executions: {
        parameters: {
            query?: {
                cursor?: string;
                limit?: number;
                status?: string;
            };
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionList"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    run_flow: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: {
            content: {
                "application/json": components["schemas"]["RunRequest"] | null;
            };
        };
        responses: {
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionCreated"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    flows_list_versions: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VersionSummary"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    flows_get_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
                /** @description Número de versión */
                version: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VersionDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    flows_restore_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
                /** @description Versión a restaurar */
                version: number;
            };
            cookie?: never;
        };
        requestBody?: {
            content: {
                "application/json": components["schemas"]["RestoreRequest"] | null;
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FlowDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    create_webhook_token: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WebhookToken"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    revoke_webhook_token: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    cron_preview: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CronConfig"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CronPreview"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    healthz: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Health"];
                };
            };
        };
    };
    list_historiales: {
        parameters: {
            query?: {
                cursor?: string;
                limit?: number;
                ownerId?: string;
                processId?: string;
                status?: components["schemas"]["HistorialStatus"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialPage"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    create_historial: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateHistorial"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    get_historial: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    delete_historial: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    historial_activity: {
        parameters: {
            query?: {
                /** @description `nextCursor` de la página anterior. */
                cursor?: string;
                /** @description Máximo de entradas (por defecto 50, máximo 200). */
                limit?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TimelinePage"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    cancel_historial: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            /** @description Transición no válida */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    finish_historial: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            /** @description Transición no válida */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    start_historial: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            /** @description Transición no válida */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    attach_files: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                step_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AttachFiles"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AttachmentView"][];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    add_comment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                step_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewComment"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["StepComment"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    finish_step: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                step_id: string;
            };
            cookie?: never;
        };
        /** @description Opcional */
        requestBody?: {
            content: {
                "application/json": components["schemas"]["StepTransition"] | null;
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            /** @description Transición no válida */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    skip_step: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                step_id: string;
            };
            cookie?: never;
        };
        /** @description Opcional */
        requestBody?: {
            content: {
                "application/json": components["schemas"]["StepTransition"] | null;
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            /** @description Transición no válida */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    start_step: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                step_id: string;
            };
            cookie?: never;
        };
        /** @description Opcional */
        requestBody?: {
            content: {
                "application/json": components["schemas"]["StepTransition"] | null;
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HistorialDetail"];
                };
            };
            /** @description Transición no válida */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_integrations: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IntegrationStatus"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    unlink: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description github | gitlab */
                provider: components["schemas"]["ProviderKind"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    callback: {
        parameters: {
            query?: {
                code?: string | null;
                error?: string | null;
                state?: string | null;
            };
            header?: never;
            path: {
                /** @description github | gitlab */
                provider: components["schemas"]["ProviderKind"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Redirección a la página de integraciones */
            303: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    connect: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description github | gitlab */
                provider: components["schemas"]["ProviderKind"];
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Redirección al proveedor */
            303: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    webhook_github: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": string;
            };
        };
        responses: {
            /** @description Aceptado: sincronización en curso */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Evento ignorado */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Firma inválida */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    webhook_gitlab: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": string;
            };
        };
        responses: {
            /** @description Aceptado: sincronización en curso */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Evento ignorado */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Token inválido */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_nodes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgNodeList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_node: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateOrgNode"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgNodeView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_node: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgNodeView"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_node: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["UpdateOrgNode"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgNodeView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_node: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    move_node: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MoveOrgNode"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgNodeView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_subordinates: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SubordinateList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    portal_list_processes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PortalProcess"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    stream: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description text/event-stream */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "text/event-stream": unknown;
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    portal_list_todos: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PortalTodo"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    portal_get_todo: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PortalTodo"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    procesos_list_processes: {
        parameters: {
            query?: {
                /** @description Filtro por título (sin distinguir mayúsculas ni tildes). */
                q?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ProcessList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_process: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateProcess"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ProcessDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Padre inexistente o no visible */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_process: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ProcessDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_process: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["UpdateProcess"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ProcessDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description La versión cambió (expectedVersion) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_process: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Tiene ejecuciones (historial) asociadas */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    process_activity: {
        parameters: {
            query?: {
                cursor?: number;
                /** @description Incluir la actividad de los descendientes visibles. */
                includeChildren?: boolean;
                limit?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ActivityPage"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    move_process: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MoveProcess"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MoveResult"];
                };
            };
            /** @description Crearía un ciclo */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_binding: {
        parameters: {
            query?: {
                /** @description Consultar al proveedor si los bloques están desactualizados (por defecto `true`). */
                remote?: boolean | null;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RepoBindingDto"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    put_binding: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RepoBindingInput"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RepoBindingDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    delete_binding: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    commit_block: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CommitInput"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CommitDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    sync_binding: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SyncOutcome"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    create_webhook: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["WebhookDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    procesos_list_versions: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VersionList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    procesos_diff_versions: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                a: number;
                b: number;
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VersionDiff"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    procesos_get_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
                v: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ProcessVersionDetail"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    procesos_restore_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
                v: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ProcessDetail"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    reorder_processes: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ReorderProcesses"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReorderResult"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    subscribe: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SubscriptionInput"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SubscriptionCreated"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    unsubscribe: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["UnsubscribeInput"];
            };
        };
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    vapid_public_key: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VapidPublicKey"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    readyz: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Health"];
                };
            };
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    search: {
        parameters: {
            query?: {
                /** @description Texto a buscar (2 a 200 caracteres). Admite sintaxis web: `"frase exacta"`, `-excluir`, `or`. */
                q?: string;
                /** @description Tipos separados por comas: `process,bitacora,todo,client` (por defecto, todos los permitidos). */
                types?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SearchResults"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_tags: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TagList"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_tag: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TagInput"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TagView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_tag: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TagInput"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TagView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_tag: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    todos_list_todos: {
        parameters: {
            query?: {
                cursor?: string;
                /** @description Vencimiento desde (RFC 3339, inclusive). */
                dueFrom?: string;
                /** @description Vencimiento hasta (RFC 3339, inclusive). */
                dueTo?: string;
                /** @description Por defecto 50, máximo 200. */
                limit?: number;
                processId?: string;
                status?: components["schemas"]["TodoStatus"];
                tagId?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoPage"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_todo: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TodoInput"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    todos_get_todo: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoView"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_todo: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TodoInput"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_todo: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    patch_todo: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TodoPatch"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    transition: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description start | pause | complete | reopen | cancel */
                action: string;
                id: string;
            };
            cookie?: never;
        };
        /** @description Motivo opcional */
        requestBody?: {
            content: {
                "application/json": components["schemas"]["TransitionInput"] | null;
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TransitionResult"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_events: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoEventView"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    start_historial_from_todo: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        /** @description Opcional */
        requestBody?: {
            content: {
                "application/json": components["schemas"]["StartHistorialInput"] | null;
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["StartHistorialResult"];
                };
            };
            /** @description Sin proceso o proceso no visible */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Ya tiene historial o está terminada */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    todo_counts: {
        parameters: {
            query?: {
                /** @description `true`: las de mis subordinados en el organigrama (sin incluir las mías). */
                team?: boolean;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoCounts"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    quick_add: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["QuickAddInput"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TodoView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    team_todos: {
        parameters: {
            query?: {
                dueFrom?: string;
                dueTo?: string;
                /** @description Usuario raíz del equipo (por defecto, quien consulta). */
                rootUserId?: string;
                status?: components["schemas"]["TodoStatus"];
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeamGroup"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_users: {
        parameters: {
            query?: {
                /** @description `nextCursor` de la página anterior. */
                cursor?: string;
                /** @description Máximo de resultados (por defecto 50, máximo 200). */
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["UserPage"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_user: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del usuario */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["UserView"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_user: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del usuario */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Eliminado */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Último administrador activo */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_user: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id del usuario */
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["UpdateUserRequest"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["UserView"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Dejaría la organización sin administradores */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_invitations: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["InvitationView"][];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_invitation: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateInvitationRequest"];
            };
        };
        responses: {
            /** @description Creada; el token y la URL se muestran una sola vez */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CreatedInvitation"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Ya existe un usuario con ese email */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    revoke_invitation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id de la invitación */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Revocada */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description Ya fue aceptada */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    trigger_flow: {
        parameters: {
            query?: never;
            header: {
                /** @description Token del webhook */
                "X-Kimeku-Webhook-Token": string;
            };
            path: {
                /** @description Id del flow */
                id: string;
            };
            cookie?: never;
        };
        /** @description JSON (máx. 1 MiB); llega como `input` */
        requestBody?: {
            content: {
                "application/json": Record<string, never> | null;
            };
        };
        responses: {
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionCreated"];
                };
            };
            /** @description Token en la URL o JSON no válido */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Flow inexistente, inactivo, sin token o token incorrecto */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
}
