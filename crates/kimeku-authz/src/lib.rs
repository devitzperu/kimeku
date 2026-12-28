//! Modelo de pertenencia y permisos de Kimeku.
//!
//! **Único punto de decisión**: [`can`]. Es una función pura (sin E/S): el servidor
//! carga los datos de pertenencia del recurso ([`Resource`]) y del usuario
//! ([`Principal`]) y pregunta. Los handlers HTTP deben llamarla SIEMPRE; el
//! middleware solo autentica, nunca autoriza.
//!
//! Reglas generales:
//! - Nada cruza organizaciones (`org_id`).
//! - `CLIENT` solo ve lo compartido explícitamente con su cliente y nunca escribe.
//! - Las API keys además están limitadas por sus scopes.
//! - Las áreas limitan la visibilidad de un proceso solo si el proceso tiene áreas.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Role {
    Client,
    Viewer,
    Editor,
    Admin,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ADMIN" => Some(Self::Admin),
            "EDITOR" => Some(Self::Editor),
            "VIEWER" => Some(Self::Viewer),
            "CLIENT" => Some(Self::Client),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "ADMIN",
            Self::Editor => "EDITOR",
            Self::Viewer => "VIEWER",
            Self::Client => "CLIENT",
        }
    }
    /// Roles internos (no cliente).
    pub fn is_internal(self) -> bool {
        self != Self::Client
    }
    fn at_least(self, min: Role) -> bool {
        self.is_internal() && self >= min
    }
}

/// Scopes de API keys. Una sesión de navegador tiene todos los scopes de su rol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "read:processes")]
    ReadProcesses,
    #[serde(rename = "write:processes")]
    WriteProcesses,
    #[serde(rename = "read:bitacora")]
    ReadBitacora,
    #[serde(rename = "write:bitacora")]
    WriteBitacora,
    #[serde(rename = "read:historial")]
    ReadHistorial,
    #[serde(rename = "write:historial")]
    WriteHistorial,
    #[serde(rename = "read:todos")]
    ReadTodos,
    #[serde(rename = "write:todos")]
    WriteTodos,
    #[serde(rename = "read:flows")]
    ReadFlows,
    #[serde(rename = "write:flows")]
    WriteFlows,
    #[serde(rename = "execute:flows")]
    ExecuteFlows,
    #[serde(rename = "read:files")]
    ReadFiles,
    #[serde(rename = "write:files")]
    WriteFiles,
    #[serde(rename = "admin")]
    Admin,
}

impl Scope {
    pub const ALL: &'static [Scope] = &[
        Scope::ReadProcesses,
        Scope::WriteProcesses,
        Scope::ReadBitacora,
        Scope::WriteBitacora,
        Scope::ReadHistorial,
        Scope::WriteHistorial,
        Scope::ReadTodos,
        Scope::WriteTodos,
        Scope::ReadFlows,
        Scope::WriteFlows,
        Scope::ExecuteFlows,
        Scope::ReadFiles,
        Scope::WriteFiles,
        Scope::Admin,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Scope::ReadProcesses => "read:processes",
            Scope::WriteProcesses => "write:processes",
            Scope::ReadBitacora => "read:bitacora",
            Scope::WriteBitacora => "write:bitacora",
            Scope::ReadHistorial => "read:historial",
            Scope::WriteHistorial => "write:historial",
            Scope::ReadTodos => "read:todos",
            Scope::WriteTodos => "write:todos",
            Scope::ReadFlows => "read:flows",
            Scope::WriteFlows => "write:flows",
            Scope::ExecuteFlows => "execute:flows",
            Scope::ReadFiles => "read:files",
            Scope::WriteFiles => "write:files",
            Scope::Admin => "admin",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|sc| sc.as_str() == s)
    }

    /// Descripción breve (en español) para mostrar en la interfaz.
    pub fn label(self) -> &'static str {
        match self {
            Scope::ReadProcesses => "Leer procesos y catálogos",
            Scope::WriteProcesses => "Crear y editar procesos",
            Scope::ReadBitacora => "Leer bitácora",
            Scope::WriteBitacora => "Escribir en la bitácora",
            Scope::ReadHistorial => "Leer historial de ejecuciones",
            Scope::WriteHistorial => "Registrar ejecuciones",
            Scope::ReadTodos => "Leer actividades",
            Scope::WriteTodos => "Crear y editar actividades",
            Scope::ReadFlows => "Leer flujos",
            Scope::WriteFlows => "Editar flujos",
            Scope::ExecuteFlows => "Ejecutar flujos",
            Scope::ReadFiles => "Descargar archivos",
            Scope::WriteFiles => "Subir archivos",
            Scope::Admin => "Administración (todo)",
        }
    }

    /// Scopes que `p` puede conceder a una API key nueva: los permitidos para su rol
    /// ([`Scope::allowed_for_role`]) y, si la petición llega con una API key, solo los que
    /// esa clave ya tiene.
    pub fn grantable_by(p: &Principal) -> Vec<Scope> {
        Self::ALL
            .iter()
            .copied()
            .filter(|s| s.allowed_for_role(p.role) && p.has_scope(*s))
            .collect()
    }

    /// Scope de solo lectura.
    pub fn is_read(self) -> bool {
        self.as_str().starts_with("read:")
    }

    /// ¿Puede un usuario con `role` conceder este scope a una API key propia?
    ///
    /// Una API key nunca da más de lo que permite el rol (además, `can` sigue
    /// comprobando el rol en cada petición), pero se rechaza al crearla para que el
    /// usuario vea con claridad lo que la clave podrá hacer:
    /// - `VIEWER`: solo scopes `read:*`.
    /// - `EDITOR`: lectura, escritura y `execute:flows`; nunca `admin`.
    /// - `ADMIN`: todos.
    /// - `CLIENT`: ninguno (los clientes no usan la API pública).
    pub fn allowed_for_role(self, role: Role) -> bool {
        match role {
            Role::Admin => true,
            Role::Editor => self != Scope::Admin,
            Role::Viewer => self.is_read(),
            Role::Client => false,
        }
    }
}

/// Quién hace la petición.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub user_id: String,
    pub org_id: String,
    pub role: Role,
    /// Solo para `Role::Client`.
    pub client_id: Option<String>,
    /// Áreas a las que pertenece el usuario.
    pub area_ids: Vec<String>,
    /// `None` = sesión de navegador (sin límite de scopes); `Some` = API key.
    pub scopes: Option<Vec<Scope>>,
    /// Id de la API key, si la petición llegó con una.
    pub api_key_id: Option<String>,
}

impl Principal {
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin
    }
    pub fn has_scope(&self, scope: Scope) -> bool {
        match &self.scopes {
            None => true,
            Some(list) => list.contains(&scope) || list.contains(&Scope::Admin),
        }
    }
    fn in_any_area(&self, areas: &[String]) -> bool {
        areas.iter().any(|a| self.area_ids.contains(a))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Read,
    Create,
    Update,
    Delete,
    /// Mover / reordenar en la jerarquía.
    Move,
    /// Ejecutar (flows) o avanzar pasos (historial).
    Execute,
    /// Comentar o adjuntar.
    Comment,
    /// Administrar (usuarios, API keys de otros, configuración).
    Manage,
}

/// Datos de pertenencia de un proceso.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessInfo {
    pub org_id: String,
    pub created_by: Option<String>,
    /// Si está vacío, el proceso es visible para toda la organización.
    pub area_ids: Vec<String>,
    /// Clientes con los que se comparte el proceso.
    pub client_ids: Vec<String>,
}

/// Recurso sobre el que se pregunta. Cada variante lleva solo lo necesario para decidir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    /// Colección o tipo sin instancia (p. ej. "crear un proceso", "listar usuarios").
    Kind {
        org_id: String,
        kind: Kind,
    },
    Process(ProcessInfo),
    /// Flow: hereda la pertenencia del proceso al que pertenece.
    Flow {
        process: ProcessInfo,
    },
    Bitacora {
        org_id: String,
        author_id: Option<String>,
        processes: Vec<ProcessInfo>,
    },
    /// Historial (ejecución manual): dueño + proceso ejecutado.
    ///
    /// Equivale a [`Resource::HistorialRun`] con `owner_is_subordinate = false`.
    Historial {
        process: ProcessInfo,
        owner_id: Option<String>,
    },
    /// Historial con datos del organigrama: además del dueño, su superior
    /// (`owner_is_subordinate = true`: el dueño depende de quien pregunta) puede
    /// avanzar sus pasos.
    HistorialRun {
        process: ProcessInfo,
        owner_id: Option<String>,
        owner_is_subordinate: bool,
    },
    Todo {
        org_id: String,
        owner_id: String,
        visible_to_client: bool,
        client_id: Option<String>,
        owner_is_subordinate: bool,
    },
    /// Archivo: la decisión la toma el recurso padre; aquí solo el caso "pendiente".
    PendingFile {
        org_id: String,
        uploaded_by: Option<String>,
    },
    User {
        org_id: String,
        user_id: String,
    },
    ApiKey {
        org_id: String,
        owner_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Process,
    Flow,
    Bitacora,
    Historial,
    Todo,
    File,
    Area,
    Client,
    Tag,
    OrgNode,
    User,
    ApiKey,
    Settings,
    ActivityLog,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("acceso denegado")]
pub struct Forbidden;

/// Decide si `p` puede hacer `action` sobre `res`.
pub fn can(p: &Principal, action: Action, res: &Resource) -> Result<(), Forbidden> {
    if allowed(p, action, res) {
        Ok(())
    } else {
        Err(Forbidden)
    }
}

/// Visibilidad de un proceso para un usuario interno.
fn process_visible_internal(p: &Principal, info: &ProcessInfo) -> bool {
    info.area_ids.is_empty()
        || p.is_admin()
        || p.in_any_area(&info.area_ids)
        || info.created_by.as_deref() == Some(p.user_id.as_str())
}

fn process_visible(p: &Principal, info: &ProcessInfo) -> bool {
    if p.org_id != info.org_id {
        return false;
    }
    match p.role {
        Role::Client => p
            .client_id
            .as_ref()
            .is_some_and(|c| info.client_ids.contains(c)),
        _ => process_visible_internal(p, info),
    }
}

/// Editar un proceso: ADMIN, o EDITOR que lo ve (y, si tiene áreas, es miembro o autor).
fn process_editable(p: &Principal, info: &ProcessInfo) -> bool {
    p.org_id == info.org_id && p.role.at_least(Role::Editor) && process_visible_internal(p, info)
}

fn scope_for(p: &Principal, action: Action, res: &Resource) -> Option<Scope> {
    use Action::*;
    let write = !matches!(action, Read);
    Some(match res {
        // Leer el propio perfil no requiere scope (p. ej. `GET /api/auth/me` con una API key).
        Resource::User { user_id, .. } if action == Read && *user_id == p.user_id => return None,
        Resource::Process(_)
        | Resource::Kind {
            kind: Kind::Process,
            ..
        } => {
            if write {
                Scope::WriteProcesses
            } else {
                Scope::ReadProcesses
            }
        }
        Resource::Flow { .. }
        | Resource::Kind {
            kind: Kind::Flow, ..
        } => match action {
            Read => Scope::ReadFlows,
            Execute => Scope::ExecuteFlows,
            _ => Scope::WriteFlows,
        },
        Resource::Bitacora { .. }
        | Resource::Kind {
            kind: Kind::Bitacora,
            ..
        } => {
            if write {
                Scope::WriteBitacora
            } else {
                Scope::ReadBitacora
            }
        }
        Resource::Historial { .. }
        | Resource::HistorialRun { .. }
        | Resource::Kind {
            kind: Kind::Historial,
            ..
        } => {
            if write {
                Scope::WriteHistorial
            } else {
                Scope::ReadHistorial
            }
        }
        Resource::Todo { .. }
        | Resource::Kind {
            kind: Kind::Todo, ..
        } => {
            if write {
                Scope::WriteTodos
            } else {
                Scope::ReadTodos
            }
        }
        Resource::PendingFile { .. }
        | Resource::Kind {
            kind: Kind::File, ..
        } => {
            if write {
                Scope::WriteFiles
            } else {
                Scope::ReadFiles
            }
        }
        // Lectura de catálogos (áreas, clientes, tags, organigrama) con cualquier scope de lectura de procesos
        Resource::Kind {
            kind: Kind::Area | Kind::Client | Kind::Tag | Kind::OrgNode,
            ..
        } if !write => Scope::ReadProcesses,
        _ => Scope::Admin,
    })
}

fn allowed(p: &Principal, action: Action, res: &Resource) -> bool {
    // Scopes de API key
    if let Some(scope) = scope_for(p, action, res)
        && !p.has_scope(scope)
    {
        return false;
    }
    use Action::*;
    match res {
        Resource::Kind { org_id, kind } => {
            if *org_id != p.org_id {
                return false;
            }
            match (kind, action) {
                // Los clientes solo listan lo suyo (las consultas filtran por client_id).
                (Kind::Process | Kind::Todo | Kind::File, Read) => true,
                (_, _) if p.role == Role::Client => false,
                (Kind::Flow | Kind::Bitacora | Kind::Historial, Read) => true,
                (Kind::Process | Kind::Flow | Kind::Bitacora | Kind::Historial, Create) => {
                    p.role.at_least(Role::Editor)
                }
                (Kind::Todo, Create) => p.role.is_internal(),
                (Kind::File, Create) => p.role.at_least(Role::Editor),
                (Kind::Area | Kind::Client | Kind::Tag | Kind::OrgNode, Read) => true,
                (Kind::Tag, Create) => p.role.at_least(Role::Editor),
                (Kind::Area | Kind::Client | Kind::OrgNode, _) => p.is_admin(),
                (Kind::Tag, _) => p.is_admin(),
                (Kind::User, Read) => true,
                (Kind::User | Kind::Settings, _) => p.is_admin(),
                (Kind::ApiKey, Read | Create) => p.role.is_internal(),
                (Kind::ApiKey, _) => p.is_admin(),
                (Kind::ActivityLog, Read) => p.is_admin(),
                _ => false,
            }
        }
        Resource::Process(info) => match action {
            Read => process_visible(p, info),
            Update | Move | Comment => process_editable(p, info),
            Delete => p.is_admin() && p.org_id == info.org_id,
            Create => process_editable(p, info), // crear un hijo
            Execute => p.role.at_least(Role::Editor) && process_visible(p, info),
            Manage => p.is_admin() && p.org_id == info.org_id,
        },
        Resource::Flow { process } => match action {
            Read => p.role.is_internal() && process_visible(p, process),
            Create | Update | Move => process_editable(p, process),
            Delete | Manage => p.is_admin() && p.org_id == process.org_id,
            Execute => p.role.at_least(Role::Editor) && process_visible(p, process),
            Comment => false,
        },
        Resource::Bitacora {
            org_id,
            author_id,
            processes,
        } => {
            if *org_id != p.org_id || !p.role.is_internal() {
                return false;
            }
            let all_visible = processes.iter().all(|pi| process_visible_internal(p, pi));
            let is_author = author_id.as_deref() == Some(p.user_id.as_str());
            match action {
                // El autor siempre ve su propia bitácora.
                Read => all_visible || is_author,
                Update => {
                    all_visible && (p.is_admin() || (is_author && p.role.at_least(Role::Editor)))
                }
                Comment | Create => all_visible && p.role.at_least(Role::Editor),
                Delete | Manage => p.is_admin(),
                Move | Execute => false,
            }
        }
        Resource::Historial { process, owner_id } => {
            historial_allowed(p, action, process, owner_id.as_deref(), false)
        }
        Resource::HistorialRun {
            process,
            owner_id,
            owner_is_subordinate,
        } => historial_allowed(
            p,
            action,
            process,
            owner_id.as_deref(),
            *owner_is_subordinate,
        ),
        Resource::Todo {
            org_id,
            owner_id,
            visible_to_client,
            client_id,
            owner_is_subordinate,
        } => {
            if *org_id != p.org_id {
                return false;
            }
            let is_owner = *owner_id == p.user_id;
            match p.role {
                Role::Client => {
                    action == Read
                        && *visible_to_client
                        && client_id.is_some()
                        && *client_id == p.client_id
                }
                _ => match action {
                    Read => is_owner || *owner_is_subordinate || p.is_admin(),
                    Update | Execute | Delete | Comment | Move => is_owner,
                    Create => true,
                    Manage => p.is_admin(),
                },
            }
        }
        Resource::PendingFile {
            org_id,
            uploaded_by,
        } => {
            // Solo quien subió el archivo puede verlo o adjuntarlo mientras está pendiente.
            *org_id == p.org_id
                && p.role.is_internal()
                && uploaded_by.as_deref() == Some(p.user_id.as_str())
                && matches!(action, Read | Update | Delete)
        }
        Resource::User { org_id, user_id } => {
            if *org_id != p.org_id {
                return false;
            }
            let is_self = *user_id == p.user_id;
            match action {
                Read => is_self || p.role.is_internal(),
                Update => is_self || p.is_admin(),
                // Un admin no puede borrarse a sí mismo (evita quedarse sin administradores).
                Delete => p.is_admin() && !is_self,
                _ => p.is_admin(),
            }
        }
        Resource::ApiKey { org_id, owner_id } => {
            *org_id == p.org_id && p.role.is_internal() && (*owner_id == p.user_id || p.is_admin())
        }
    }
}

/// Historial: ver si se ve el proceso (o si es propio); avanzar pasos el dueño, su
/// superior en el organigrama o un ADMIN (siempre con rol EDITOR o superior).
fn historial_allowed(
    p: &Principal,
    action: Action,
    process: &ProcessInfo,
    owner_id: Option<&str>,
    owner_is_subordinate: bool,
) -> bool {
    use Action::*;
    if process.org_id != p.org_id || !p.role.is_internal() {
        return false;
    }
    let visible = process_visible_internal(p, process);
    let is_owner = owner_id == Some(p.user_id.as_str());
    let editor = p.role.at_least(Role::Editor);
    match action {
        Read => visible || is_owner,
        Comment => (visible || is_owner) && editor,
        Execute | Update => visible && editor && (p.is_admin() || is_owner || owner_is_subordinate),
        Create => visible && editor,
        Delete | Manage => p.is_admin(),
        Move => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn principal(role: Role) -> Principal {
        Principal {
            user_id: "u1".into(),
            org_id: "o1".into(),
            role,
            client_id: if role == Role::Client {
                Some("c1".into())
            } else {
                None
            },
            area_ids: vec!["a1".into()],
            scopes: None,
            api_key_id: None,
        }
    }

    fn process(areas: &[&str], clients: &[&str]) -> ProcessInfo {
        ProcessInfo {
            org_id: "o1".into(),
            created_by: Some("otro".into()),
            area_ids: areas.iter().map(|s| s.to_string()).collect(),
            client_ids: clients.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn other_org_is_always_denied() {
        let mut p = principal(Role::Admin);
        p.org_id = "o2".into();
        assert!(can(&p, Action::Read, &Resource::Process(process(&[], &[]))).is_err());
    }

    #[test]
    fn process_without_areas_visible_to_all_internal() {
        let res = Resource::Process(process(&[], &[]));
        assert!(can(&principal(Role::Viewer), Action::Read, &res).is_ok());
        assert!(can(&principal(Role::Viewer), Action::Update, &res).is_err());
        assert!(can(&principal(Role::Editor), Action::Update, &res).is_ok());
        assert!(can(&principal(Role::Editor), Action::Delete, &res).is_err());
        assert!(can(&principal(Role::Admin), Action::Delete, &res).is_ok());
    }

    #[test]
    fn areas_restrict_visibility() {
        let other_area = Resource::Process(process(&["a2"], &[]));
        assert!(can(&principal(Role::Editor), Action::Read, &other_area).is_err());
        assert!(can(&principal(Role::Admin), Action::Read, &other_area).is_ok());
        let my_area = Resource::Process(process(&["a1"], &[]));
        assert!(can(&principal(Role::Viewer), Action::Read, &my_area).is_ok());
    }

    #[test]
    fn client_sees_only_shared_and_never_writes() {
        let shared = Resource::Process(process(&[], &["c1"]));
        let not_shared = Resource::Process(process(&[], &["c2"]));
        let c = principal(Role::Client);
        assert!(can(&c, Action::Read, &shared).is_ok());
        assert!(can(&c, Action::Read, &not_shared).is_err());
        assert!(can(&c, Action::Update, &shared).is_err());
        assert!(can(&c, Action::Comment, &shared).is_err());
        let hist = Resource::Historial {
            process: process(&[], &["c1"]),
            owner_id: None,
        };
        assert!(can(&c, Action::Comment, &hist).is_err());
    }

    #[test]
    fn api_key_scopes_limit_access() {
        let mut p = principal(Role::Admin);
        p.scopes = Some(vec![Scope::ReadProcesses]);
        let res = Resource::Process(process(&[], &[]));
        assert!(can(&p, Action::Read, &res).is_ok());
        assert!(can(&p, Action::Update, &res).is_err());
    }

    #[test]
    fn pending_file_only_uploader() {
        let f = Resource::PendingFile {
            org_id: "o1".into(),
            uploaded_by: Some("u1".into()),
        };
        assert!(can(&principal(Role::Editor), Action::Update, &f).is_ok());
        let f2 = Resource::PendingFile {
            org_id: "o1".into(),
            uploaded_by: Some("u2".into()),
        };
        assert!(can(&principal(Role::Admin), Action::Update, &f2).is_err());
    }

    #[test]
    fn grantable_scopes_follow_role_and_key() {
        let viewer = principal(Role::Viewer);
        assert!(Scope::grantable_by(&viewer).iter().all(|s| s.is_read()));
        let editor = principal(Role::Editor);
        let g = Scope::grantable_by(&editor);
        assert!(!g.contains(&Scope::Admin) && g.contains(&Scope::ExecuteFlows));
        assert!(Scope::grantable_by(&principal(Role::Client)).is_empty());
        assert_eq!(
            Scope::grantable_by(&principal(Role::Admin)).len(),
            Scope::ALL.len()
        );
        let mut key = principal(Role::Admin);
        key.scopes = Some(vec![Scope::ReadTodos]);
        assert_eq!(Scope::grantable_by(&key), vec![Scope::ReadTodos]);
        assert!(Scope::ALL.iter().all(|s| !s.label().is_empty()));
    }

    #[test]
    fn todo_owner_and_superiors() {
        let t = Resource::Todo {
            org_id: "o1".into(),
            owner_id: "u2".into(),
            visible_to_client: false,
            client_id: None,
            owner_is_subordinate: true,
        };
        assert!(can(&principal(Role::Viewer), Action::Read, &t).is_ok());
        assert!(can(&principal(Role::Viewer), Action::Update, &t).is_err());
    }
}
