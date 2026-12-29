//! Matriz de permisos rol × acción × recurso de `kimeku_authz::can` (tabla exhaustiva).
//!
//! Cada fila es un recurso de prueba con 8 máscaras, una por acción en el orden
//! `Read, Create, Update, Delete, Move, Execute, Comment, Manage`. Cada máscara tiene
//! 4 posiciones, una por rol en el orden `ADMIN, EDITOR, VIEWER, CLIENT`: la letra del
//! rol (`A`, `E`, `V`, `C`) si está permitido y `.` si no.
//!
//! El principal de prueba es siempre el usuario `u1` de la organización `o1`, miembro
//! del área `a1`; como `CLIENT` pertenece al cliente `c1`.
//!
//! No necesita base de datos.

use std::collections::BTreeSet;

use kimeku_authz::{Action, Kind, Principal, ProcessInfo, Resource, Role, Scope, can};

const ROLES: [Role; 4] = [Role::Admin, Role::Editor, Role::Viewer, Role::Client];
const ROLE_LETTERS: [char; 4] = ['A', 'E', 'V', 'C'];
const ACTIONS: [Action; 8] = [
    Action::Read,
    Action::Create,
    Action::Update,
    Action::Delete,
    Action::Move,
    Action::Execute,
    Action::Comment,
    Action::Manage,
];

fn principal(role: Role) -> Principal {
    Principal {
        user_id: "u1".into(),
        org_id: "o1".into(),
        role,
        client_id: (role == Role::Client).then(|| "c1".into()),
        area_ids: vec!["a1".into()],
        scopes: None,
        api_key_id: None,
    }
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn process(org: &str, created_by: &str, areas: &[&str], clients: &[&str]) -> ProcessInfo {
    ProcessInfo {
        org_id: org.into(),
        created_by: Some(created_by.into()),
        area_ids: strs(areas),
        client_ids: strs(clients),
    }
}

/// Proceso de `o1` creado por otro usuario.
fn p(areas: &[&str], clients: &[&str]) -> ProcessInfo {
    process("o1", "otro", areas, clients)
}

fn kind(k: Kind) -> Resource {
    Resource::Kind {
        org_id: "o1".into(),
        kind: k,
    }
}

fn todo(owner: &str, sub: bool, visible: bool, client: Option<&str>) -> Resource {
    Resource::Todo {
        org_id: "o1".into(),
        owner_id: owner.into(),
        visible_to_client: visible,
        client_id: client.map(Into::into),
        owner_is_subordinate: sub,
    }
}

fn bitacora(org: &str, author: Option<&str>, processes: Vec<ProcessInfo>) -> Resource {
    Resource::Bitacora {
        org_id: org.into(),
        author_id: author.map(Into::into),
        processes,
    }
}

fn hist(process: ProcessInfo, owner: Option<&str>) -> Resource {
    Resource::Historial {
        process,
        owner_id: owner.map(Into::into),
    }
}

struct Row {
    name: &'static str,
    res: Resource,
    masks: [&'static str; 8],
}

fn row(name: &'static str, res: Resource, masks: [&'static str; 8]) -> Row {
    Row { name, res, masks }
}

/// Misma máscara para las 8 acciones.
fn all(m: &'static str) -> [&'static str; 8] {
    [m; 8]
}

fn variant(r: &Resource) -> &'static str {
    // Sin comodín: un recurso nuevo obliga a ampliar la matriz.
    match r {
        Resource::Kind { .. } => "Kind",
        Resource::Process(_) => "Process",
        Resource::Flow { .. } => "Flow",
        Resource::Bitacora { .. } => "Bitacora",
        Resource::Historial { .. } => "Historial",
        Resource::HistorialRun { .. } => "HistorialRun",
        Resource::Todo { .. } => "Todo",
        Resource::PendingFile { .. } => "PendingFile",
        Resource::User { .. } => "User",
        Resource::ApiKey { .. } => "ApiKey",
    }
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Process => "Process",
        Kind::Flow => "Flow",
        Kind::Bitacora => "Bitacora",
        Kind::Historial => "Historial",
        Kind::Todo => "Todo",
        Kind::File => "File",
        Kind::Area => "Area",
        Kind::Client => "Client",
        Kind::Tag => "Tag",
        Kind::OrgNode => "OrgNode",
        Kind::User => "User",
        Kind::ApiKey => "ApiKey",
        Kind::Settings => "Settings",
        Kind::ActivityLog => "ActivityLog",
    }
}

const ALL_KINDS: [Kind; 14] = [
    Kind::Process,
    Kind::Flow,
    Kind::Bitacora,
    Kind::Historial,
    Kind::Todo,
    Kind::File,
    Kind::Area,
    Kind::Client,
    Kind::Tag,
    Kind::OrgNode,
    Kind::User,
    Kind::ApiKey,
    Kind::Settings,
    Kind::ActivityLog,
];

#[rustfmt::skip]
fn matrix() -> Vec<Row> {
    //                                        Read    Create  Update  Delete  Move    Execute Comment Manage
    vec![
        // ── Colecciones (Kind) ──
        row("kind process", kind(Kind::Process),
            ["AEVC", "AE..", "....", "....", "....", "....", "....", "...."]),
        row("kind flow", kind(Kind::Flow),
            ["AEV.", "AE..", "....", "....", "....", "....", "....", "...."]),
        row("kind bitacora", kind(Kind::Bitacora),
            ["AEV.", "AE..", "....", "....", "....", "....", "....", "...."]),
        row("kind historial", kind(Kind::Historial),
            ["AEV.", "AE..", "....", "....", "....", "....", "....", "...."]),
        row("kind todo", kind(Kind::Todo),
            ["AEVC", "AEV.", "....", "....", "....", "....", "....", "...."]),
        row("kind file", kind(Kind::File),
            ["AEVC", "AE..", "....", "....", "....", "....", "....", "...."]),
        row("kind area", kind(Kind::Area),
            ["AEV.", "A...", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("kind client", kind(Kind::Client),
            ["AEV.", "A...", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("kind org node", kind(Kind::OrgNode),
            ["AEV.", "A...", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("kind tag", kind(Kind::Tag),
            ["AEV.", "AE..", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("kind user", kind(Kind::User),
            ["AEV.", "A...", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("kind settings", kind(Kind::Settings), all("A...")),
        row("kind api key", kind(Kind::ApiKey),
            ["AEV.", "AEV.", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("kind activity log", kind(Kind::ActivityLog),
            ["A...", "....", "....", "....", "....", "....", "....", "...."]),
        row("kind process de otra org",
            Resource::Kind { org_id: "o2".into(), kind: Kind::Process }, all("....")),
        row("kind user de otra org",
            Resource::Kind { org_id: "o2".into(), kind: Kind::User }, all("....")),

        // ── Procesos ──
        row("proceso sin áreas", Resource::Process(p(&[], &[])),
            ["AEV.", "AE..", "AE..", "A...", "AE..", "AE..", "AE..", "A..."]),
        row("proceso de mi área", Resource::Process(p(&["a1"], &[])),
            ["AEV.", "AE..", "AE..", "A...", "AE..", "AE..", "AE..", "A..."]),
        row("proceso de otra área, compartido con mi cliente", Resource::Process(p(&["a2"], &["c1"])),
            ["A..C", "A...", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("proceso de otra área creado por mí", Resource::Process(process("o1", "u1", &["a2"], &[])),
            ["AEV.", "AE..", "AE..", "A...", "AE..", "AE..", "AE..", "A..."]),
        row("proceso compartido con otro cliente", Resource::Process(p(&[], &["c2"])),
            ["AEV.", "AE..", "AE..", "A...", "AE..", "AE..", "AE..", "A..."]),
        row("proceso de varias áreas (una mía)", Resource::Process(p(&["a2", "a1"], &["c1"])),
            ["AEVC", "AE..", "AE..", "A...", "AE..", "AE..", "AE..", "A..."]),
        row("proceso de otra org (compartido con c1)",
            Resource::Process(process("o2", "u1", &[], &["c1"])), all("....")),

        // ── Flows (heredan del proceso) ──
        row("flow de proceso sin áreas compartido con c1", Resource::Flow { process: p(&[], &["c1"]) },
            ["AEV.", "AE..", "AE..", "A...", "AE..", "AE..", "....", "A..."]),
        row("flow de proceso de otra área", Resource::Flow { process: p(&["a2"], &["c1"]) },
            ["A...", "A...", "A...", "A...", "A...", "A...", "....", "A..."]),
        row("flow de otra org", Resource::Flow { process: process("o2", "u1", &[], &[]) },
            all("....")),

        // ── Bitácora ──
        row("bitácora ajena", bitacora("o1", Some("otro"), vec![p(&[], &[])]),
            ["AEV.", "AE..", "A...", "A...", "....", "....", "AE..", "A..."]),
        row("bitácora propia", bitacora("o1", Some("u1"), vec![p(&[], &[])]),
            ["AEV.", "AE..", "AE..", "A...", "....", "....", "AE..", "A..."]),
        row("bitácora sin procesos ni autor", bitacora("o1", None, vec![]),
            ["AEV.", "AE..", "A...", "A...", "....", "....", "AE..", "A..."]),
        row("bitácora ajena de proceso de otra área", bitacora("o1", Some("otro"), vec![p(&[], &[]), p(&["a2"], &["c1"])]),
            ["A...", "A...", "A...", "A...", "....", "....", "A...", "A..."]),
        row("bitácora propia de proceso de otra área", bitacora("o1", Some("u1"), vec![p(&["a2"], &[])]),
            ["AEV.", "A...", "A...", "A...", "....", "....", "A...", "A..."]),
        row("bitácora de otra org", bitacora("o2", Some("u1"), vec![]), all("....")),

        // ── Historial ──
        row("historial ajeno", hist(p(&[], &["c1"]), Some("otro")),
            ["AEV.", "AE..", "A...", "A...", "....", "A...", "AE..", "A..."]),
        row("historial propio", hist(p(&[], &[]), Some("u1")),
            ["AEV.", "AE..", "AE..", "A...", "....", "AE..", "AE..", "A..."]),
        row("historial sin dueño", hist(p(&[], &[]), None),
            ["AEV.", "AE..", "A...", "A...", "....", "A...", "AE..", "A..."]),
        row("historial propio de proceso de otra área", hist(p(&["a2"], &[]), Some("u1")),
            ["AEV.", "A...", "A...", "A...", "....", "A...", "AE..", "A..."]),
        row("historial ajeno de proceso de otra área", hist(p(&["a2"], &["c1"]), Some("otro")),
            ["A...", "A...", "A...", "A...", "....", "A...", "A...", "A..."]),
        row("historial de un subordinado (superior)",
            Resource::HistorialRun { process: p(&[], &[]), owner_id: Some("u2".into()), owner_is_subordinate: true },
            ["AEV.", "AE..", "AE..", "A...", "....", "AE..", "AE..", "A..."]),
        row("historial ajeno (HistorialRun, sin relación)",
            Resource::HistorialRun { process: p(&[], &[]), owner_id: Some("u2".into()), owner_is_subordinate: false },
            ["AEV.", "AE..", "A...", "A...", "....", "A...", "AE..", "A..."]),
        row("historial de subordinado en proceso de otra área",
            Resource::HistorialRun { process: p(&["a2"], &[]), owner_id: Some("u2".into()), owner_is_subordinate: true },
            ["A...", "A...", "A...", "A...", "....", "A...", "A...", "A..."]),
        row("historial de otra org", hist(process("o2", "u1", &[], &[]), Some("u1")), all("....")),

        // ── Todos ──
        row("todo propio", todo("u1", false, false, None),
            ["AEV.", "AEV.", "AEV.", "AEV.", "AEV.", "AEV.", "AEV.", "A..."]),
        row("todo ajeno", todo("u2", false, false, None),
            ["A...", "AEV.", "....", "....", "....", "....", "....", "A..."]),
        row("todo de un subordinado", todo("u2", true, false, None),
            ["AEV.", "AEV.", "....", "....", "....", "....", "....", "A..."]),
        row("todo visible para mi cliente", todo("u2", false, true, Some("c1")),
            ["A..C", "AEV.", "....", "....", "....", "....", "....", "A..."]),
        row("todo visible para otro cliente", todo("u2", false, true, Some("c2")),
            ["A...", "AEV.", "....", "....", "....", "....", "....", "A..."]),
        row("todo de mi cliente pero no visible", todo("u2", false, false, Some("c1")),
            ["A...", "AEV.", "....", "....", "....", "....", "....", "A..."]),
        row("todo de otra org",
            Resource::Todo { org_id: "o2".into(), owner_id: "u1".into(), visible_to_client: true,
                             client_id: Some("c1".into()), owner_is_subordinate: true },
            all("....")),

        // ── Archivos pendientes ──
        row("archivo pendiente subido por mí",
            Resource::PendingFile { org_id: "o1".into(), uploaded_by: Some("u1".into()) },
            ["AEV.", "....", "AEV.", "AEV.", "....", "....", "....", "...."]),
        row("archivo pendiente de otro",
            Resource::PendingFile { org_id: "o1".into(), uploaded_by: Some("u2".into()) }, all("....")),
        row("archivo pendiente sin uploader",
            Resource::PendingFile { org_id: "o1".into(), uploaded_by: None }, all("....")),
        row("archivo pendiente de otra org",
            Resource::PendingFile { org_id: "o2".into(), uploaded_by: Some("u1".into()) }, all("....")),

        // ── Usuarios ──
        row("usuario: yo mismo", Resource::User { org_id: "o1".into(), user_id: "u1".into() },
            ["AEVC", "A...", "AEVC", "....", "A...", "A...", "A...", "A..."]),
        row("usuario: otro", Resource::User { org_id: "o1".into(), user_id: "u2".into() },
            ["AEV.", "A...", "A...", "A...", "A...", "A...", "A...", "A..."]),
        row("usuario de otra org", Resource::User { org_id: "o2".into(), user_id: "u1".into() },
            all("....")),

        // ── API keys ──
        row("api key propia", Resource::ApiKey { org_id: "o1".into(), owner_id: "u1".into() },
            all("AEV.")),
        row("api key de otro", Resource::ApiKey { org_id: "o1".into(), owner_id: "u2".into() },
            all("A...")),
        row("api key de otra org", Resource::ApiKey { org_id: "o2".into(), owner_id: "u1".into() },
            all("....")),
    ]
}

#[test]
fn role_action_resource_matrix() {
    let rows = matrix();
    let mut failures = Vec::new();
    let mut checks = 0;
    for r in &rows {
        for (ai, action) in ACTIONS.iter().enumerate() {
            let mask: Vec<char> = r.masks[ai].chars().collect();
            assert_eq!(mask.len(), 4, "máscara mal escrita en '{}'", r.name);
            for (ri, role) in ROLES.iter().enumerate() {
                let expected = match mask[ri] {
                    '.' => false,
                    c if c == ROLE_LETTERS[ri] => true,
                    c => panic!(
                        "máscara '{}' de '{}': letra '{c}' fuera de lugar",
                        r.masks[ai], r.name
                    ),
                };
                let actual = can(&principal(*role), *action, &r.res).is_ok();
                checks += 1;
                if actual != expected {
                    failures.push(format!(
                        "{:<55} {:?} {:?}: esperado {}, obtenido {}",
                        r.name, role, action, expected, actual
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} fallos:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(checks >= 1500, "{checks}");

    // Cobertura: todas las variantes de Resource y todos los Kind aparecen en la tabla.
    let variants: BTreeSet<&str> = rows.iter().map(|r| variant(&r.res)).collect();
    let expected_variants: BTreeSet<&str> = [
        "Kind",
        "Process",
        "Flow",
        "Bitacora",
        "Historial",
        "HistorialRun",
        "Todo",
        "PendingFile",
        "User",
        "ApiKey",
    ]
    .into_iter()
    .collect();
    assert_eq!(variants, expected_variants);
    let kinds: BTreeSet<&str> = rows
        .iter()
        .filter_map(|r| match &r.res {
            Resource::Kind { org_id, kind } if org_id == "o1" => Some(kind_name(*kind)),
            _ => None,
        })
        .collect();
    let expected_kinds: BTreeSet<&str> = ALL_KINDS.iter().map(|k| kind_name(*k)).collect();
    assert_eq!(kinds, expected_kinds);
}

#[test]
fn historial_equals_historial_run_without_superior() {
    for r in matrix() {
        let Resource::Historial { process, owner_id } = &r.res else {
            continue;
        };
        let run = Resource::HistorialRun {
            process: process.clone(),
            owner_id: owner_id.clone(),
            owner_is_subordinate: false,
        };
        for role in ROLES {
            for action in ACTIONS {
                assert_eq!(
                    can(&principal(role), action, &r.res).is_ok(),
                    can(&principal(role), action, &run).is_ok(),
                    "{} {role:?} {action:?}",
                    r.name
                );
            }
        }
    }
}

#[test]
fn other_org_denies_everything_even_with_matching_ids() {
    // Un principal de o2 con los mismos ids (usuario, áreas, cliente) no accede a nada de o1.
    for r in matrix() {
        for role in ROLES {
            let mut pr = principal(role);
            pr.org_id = "o2".into();
            for action in ACTIONS {
                if variant(&r.res) == "Kind" || r.name.contains("otra org") {
                    // Los recursos de "otra org" de la tabla son de o2: aquí son "propios".
                    continue;
                }
                assert!(
                    can(&pr, action, &r.res).is_err(),
                    "{} {role:?} {action:?}",
                    r.name
                );
            }
        }
    }
    for k in ALL_KINDS {
        for role in ROLES {
            let mut pr = principal(role);
            pr.org_id = "o2".into();
            for action in ACTIONS {
                assert!(
                    can(&pr, action, &kind(k)).is_err(),
                    "{k:?} {role:?} {action:?}"
                );
            }
        }
    }
}

// ───────────────────────── Scopes de API keys ─────────────────────────

fn with_scopes(role: Role, scopes: &[Scope]) -> Principal {
    Principal {
        scopes: Some(scopes.to_vec()),
        api_key_id: Some("k1".into()),
        ..principal(role)
    }
}

#[test]
fn api_key_scope_matrix() {
    use Action::*;
    use Scope::*;
    let proc_ = || Resource::Process(p(&[], &[]));
    let flow = || Resource::Flow {
        process: p(&[], &[]),
    };
    let bit = || bitacora("o1", Some("u1"), vec![p(&[], &[])]);
    let his = || hist(p(&[], &[]), Some("u1"));
    let run = || Resource::HistorialRun {
        process: p(&[], &[]),
        owner_id: Some("u2".into()),
        owner_is_subordinate: true,
    };
    let my_todo = || todo("u1", false, false, None);
    let pending = || Resource::PendingFile {
        org_id: "o1".into(),
        uploaded_by: Some("u1".into()),
    };
    let me = || Resource::User {
        org_id: "o1".into(),
        user_id: "u1".into(),
    };
    let other_user = || Resource::User {
        org_id: "o1".into(),
        user_id: "u2".into(),
    };
    let my_key = || Resource::ApiKey {
        org_id: "o1".into(),
        owner_id: "u1".into(),
    };

    // (rol, scopes, acción, recurso, permitido)
    let table: Vec<(Role, Vec<Scope>, Action, Resource, bool)> = vec![
        // read:processes
        (Role::Admin, vec![ReadProcesses], Read, proc_(), true),
        (Role::Admin, vec![ReadProcesses], Update, proc_(), false),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::Process),
            true,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Create,
            kind(Kind::Process),
            false,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::Area),
            true,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::Client),
            true,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::Tag),
            true,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::OrgNode),
            true,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Create,
            kind(Kind::Tag),
            false,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Create,
            kind(Kind::Area),
            false,
        ),
        (Role::Admin, vec![ReadProcesses], Read, bit(), false),
        (Role::Admin, vec![ReadProcesses], Read, flow(), false),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::User),
            false,
        ),
        (Role::Admin, vec![ReadProcesses], Read, me(), true),
        (Role::Admin, vec![ReadProcesses], Update, me(), false),
        (Role::Admin, vec![ReadProcesses], Read, other_user(), false),
        (Role::Admin, vec![ReadProcesses], Read, my_key(), false),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::ApiKey),
            false,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::Todo),
            false,
        ),
        (
            Role::Admin,
            vec![ReadProcesses],
            Read,
            kind(Kind::ActivityLog),
            false,
        ),
        // write:processes (no implica lectura)
        (Role::Admin, vec![WriteProcesses], Read, proc_(), false),
        (Role::Admin, vec![WriteProcesses], Update, proc_(), true),
        (Role::Admin, vec![WriteProcesses], Move, proc_(), true),
        (Role::Admin, vec![WriteProcesses], Delete, proc_(), true),
        (Role::Admin, vec![WriteProcesses], Comment, proc_(), true),
        (
            Role::Admin,
            vec![WriteProcesses],
            Create,
            kind(Kind::Process),
            true,
        ),
        (Role::Admin, vec![WriteProcesses], Update, flow(), false),
        // flows
        (Role::Admin, vec![ReadFlows], Read, flow(), true),
        (Role::Admin, vec![ReadFlows], Execute, flow(), false),
        (Role::Admin, vec![ExecuteFlows], Execute, flow(), true),
        (Role::Admin, vec![ExecuteFlows], Update, flow(), false),
        (Role::Admin, vec![ExecuteFlows], Read, flow(), false),
        (Role::Admin, vec![WriteFlows], Update, flow(), true),
        (
            Role::Admin,
            vec![WriteFlows],
            Create,
            kind(Kind::Flow),
            true,
        ),
        (Role::Admin, vec![WriteFlows], Execute, flow(), false),
        // bitácora
        (Role::Admin, vec![ReadBitacora], Read, bit(), true),
        (Role::Admin, vec![ReadBitacora], Update, bit(), false),
        (Role::Admin, vec![WriteBitacora], Update, bit(), true),
        (
            Role::Admin,
            vec![WriteBitacora],
            Create,
            kind(Kind::Bitacora),
            true,
        ),
        (Role::Admin, vec![WriteBitacora], Read, bit(), false),
        // historial
        (Role::Admin, vec![ReadHistorial], Read, his(), true),
        (Role::Admin, vec![ReadHistorial], Execute, his(), false),
        (Role::Admin, vec![WriteHistorial], Execute, his(), true),
        (Role::Admin, vec![WriteHistorial], Comment, his(), true),
        (Role::Editor, vec![WriteHistorial], Execute, run(), true),
        (Role::Editor, vec![ReadHistorial], Execute, run(), false),
        (Role::Admin, vec![WriteHistorial], Read, his(), false),
        // todos
        (Role::Viewer, vec![ReadTodos], Read, my_todo(), true),
        (Role::Viewer, vec![ReadTodos], Update, my_todo(), false),
        (Role::Viewer, vec![WriteTodos], Update, my_todo(), true),
        (
            Role::Viewer,
            vec![WriteTodos],
            Create,
            kind(Kind::Todo),
            true,
        ),
        (Role::Viewer, vec![ReadProcesses], Read, my_todo(), false),
        // archivos
        (Role::Editor, vec![ReadFiles], Read, pending(), true),
        (Role::Editor, vec![ReadFiles], Read, kind(Kind::File), true),
        (Role::Editor, vec![ReadFiles], Delete, pending(), false),
        (
            Role::Editor,
            vec![WriteFiles],
            Create,
            kind(Kind::File),
            true,
        ),
        (Role::Editor, vec![WriteFiles], Update, pending(), true),
        (Role::Editor, vec![WriteFiles], Read, pending(), false),
        // admin: todo lo que el rol permita
        (
            Role::Admin,
            vec![Scope::Admin],
            Read,
            kind(Kind::User),
            true,
        ),
        (
            Role::Admin,
            vec![Scope::Admin],
            Manage,
            kind(Kind::Settings),
            true,
        ),
        (
            Role::Admin,
            vec![Scope::Admin],
            Read,
            kind(Kind::ActivityLog),
            true,
        ),
        (Role::Admin, vec![Scope::Admin], Update, proc_(), true),
        (Role::Admin, vec![Scope::Admin], Execute, flow(), true),
        (Role::Admin, vec![Scope::Admin], Read, other_user(), true),
        (Role::Admin, vec![Scope::Admin], Manage, other_user(), true),
        (Role::Admin, vec![Scope::Admin], Delete, my_key(), true),
        (
            Role::Admin,
            vec![Scope::Admin],
            Create,
            kind(Kind::ApiKey),
            true,
        ),
        // sin scopes: solo el propio perfil
        (Role::Admin, vec![], Read, proc_(), false),
        (Role::Admin, vec![], Read, me(), true),
        (Role::Admin, vec![], Read, kind(Kind::Process), false),
        // el scope nunca supera al rol
        (Role::Editor, vec![Scope::Admin], Delete, proc_(), false),
        (
            Role::Editor,
            vec![Scope::Admin],
            Manage,
            kind(Kind::User),
            false,
        ),
        (
            Role::Editor,
            vec![Scope::Admin],
            Read,
            kind(Kind::ActivityLog),
            false,
        ),
        (Role::Viewer, vec![WriteProcesses], Update, proc_(), false),
        (
            Role::Viewer,
            vec![Scope::Admin],
            Create,
            kind(Kind::Process),
            false,
        ),
        (Role::Client, vec![Scope::Admin], Update, proc_(), false),
        (
            Role::Client,
            vec![Scope::Admin],
            Read,
            Resource::Process(p(&[], &["c2"])),
            false,
        ),
        // ni cruza organizaciones
        (
            Role::Admin,
            vec![Scope::Admin],
            Read,
            Resource::Process(process("o2", "u1", &[], &[])),
            false,
        ),
    ];
    let mut failures = Vec::new();
    for (i, (role, scopes, action, res, expected)) in table.iter().enumerate() {
        let actual = can(&with_scopes(*role, scopes), *action, res).is_ok();
        if actual != *expected {
            failures.push(format!(
                "#{i}: {role:?} {scopes:?} {action:?} {}: esperado {expected}, obtenido {actual}",
                variant(res)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn session_principal_has_every_scope_of_its_role() {
    // scopes = None (sesión de navegador): equivalente a tener todos los scopes.
    for r in matrix() {
        for role in ROLES {
            let all_scopes = with_scopes(role, Scope::ALL);
            for action in ACTIONS {
                assert_eq!(
                    can(&principal(role), action, &r.res).is_ok(),
                    can(&all_scopes, action, &r.res).is_ok(),
                    "{} {role:?} {action:?}",
                    r.name
                );
            }
        }
    }
}

#[test]
fn scopes_grantable_per_role() {
    use Scope::*;
    // (scope, ADMIN, EDITOR, VIEWER, CLIENT)
    let table = [
        (ReadProcesses, true, true, true, false),
        (WriteProcesses, true, true, false, false),
        (ReadBitacora, true, true, true, false),
        (WriteBitacora, true, true, false, false),
        (ReadHistorial, true, true, true, false),
        (WriteHistorial, true, true, false, false),
        (ReadTodos, true, true, true, false),
        (WriteTodos, true, true, false, false),
        (ReadFlows, true, true, true, false),
        (WriteFlows, true, true, false, false),
        (ExecuteFlows, true, true, false, false),
        (ReadFiles, true, true, true, false),
        (WriteFiles, true, true, false, false),
        (Admin, true, false, false, false),
    ];
    assert_eq!(table.len(), Scope::ALL.len());
    for (scope, a, e, v, c) in table {
        assert_eq!(scope.allowed_for_role(Role::Admin), a, "{scope:?}");
        assert_eq!(scope.allowed_for_role(Role::Editor), e, "{scope:?}");
        assert_eq!(scope.allowed_for_role(Role::Viewer), v, "{scope:?}");
        assert_eq!(scope.allowed_for_role(Role::Client), c, "{scope:?}");
        assert_eq!(Scope::parse(scope.as_str()), Some(scope));
    }
    assert_eq!(Scope::parse("READ:PROCESSES"), None);
    assert_eq!(Scope::parse(""), None);
    for role in ROLES {
        assert_eq!(Role::parse(role.as_str()), Some(role));
    }
    assert_eq!(Role::parse("admin"), None);
}
