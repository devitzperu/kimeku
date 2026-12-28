//! Definición de comandos. `-h`/`--help` y `kimeku help <comando>` muestran la ayuda de cada uno.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Parser, Debug)]
#[command(
    name = "kimeku",
    version,
    about = "Kimeku: actividades, procesos y flujos de tu empresa, con trazabilidad.",
    long_about = "Kimeku: actividades, procesos y flujos de tu empresa, con trazabilidad.\n\n\
                  Un solo binario: servidor web + herramientas de administración.\n\
                  Requiere PostgreSQL 18 o superior (recomendado 19). Solo Linux por ahora (Ubuntu como plataforma principal).",
    after_help = "Inicio rápido:\n  kimeku setup     Asistente de instalación (valida requisitos antes de continuar)\n  kimeku start     Arranca el servidor\n\nAyuda de un comando: kimeku <comando> --help  (o: kimeku help <comando>)",
    propagate_version = true
)]
pub struct Cli {
    /// Directorio con kimeku.toml y secrets.env
    #[arg(
        long,
        short = 'C',
        global = true,
        default_value = ".",
        env = "KIMEKU_HOME"
    )]
    pub dir: PathBuf,

    /// Salida en JSON (para scripts)
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Asistente de instalación: valida requisitos, crea la base de datos y los secretos, aplica migraciones y crea el primer administrador
    #[command(
        long_about = "Asistente de instalación paso a paso.\n\n\
        Valida cada requisito y se DETIENE en el primer fallo: sistema (Linux, directorios, puerto), \
        configuración (kimeku.toml, secrets.env con permisos 0600, URL pública), PostgreSQL \
        (versión >= 18, UTF-8, permisos, extensiones citext/pg_trgm/unaccent), secretos, migraciones, \
        organización y primer administrador.\n\n\
        Con --admin-url (superusuario de PostgreSQL) crea el rol y la base de datos con una contraseña \
        aleatoria; la URL del superusuario nunca se guarda.\n\n\
        Se puede volver a ejecutar: en una instalación ya configurada valida y reporta sin romper nada.",
        after_help = "Ejemplos:\n  kimeku setup\n  kimeku setup --yes --admin-url postgresql://postgres@localhost/postgres \\\n      --public-url https://kimeku.miempresa.com --admin-email admin@miempresa.com"
    )]
    Setup(SetupArgs),
    /// Crea kimeku.toml y secrets.env con secretos generados (sin tocar la base de datos)
    Init(InitArgs),
    /// Diagnóstico completo: sistema, configuración, secretos, PostgreSQL y migraciones
    #[command(
        long_about = "Diagnóstico completo: sistema, configuración, secretos (fuerza y permisos), \
        PostgreSQL (versión, UTF-8, permisos, extensiones), migraciones pendientes, directorio de datos, \
        VAPID y OAuth.\n\nSale con código distinto de 0 si encuentra errores (útil en CI). Usa --json para scripts."
    )]
    Doctor,
    /// Arranca el servidor (se detiene si faltan requisitos o hay migraciones pendientes)
    Start(StartArgs),
    /// Base de datos: crear, validar, migrar, estado, respaldo y restauración
    #[command(subcommand)]
    Db(DbCommand),
    /// Secretos: generar, listar, rotar y recifrar
    #[command(subcommand)]
    Secrets(SecretsCommand),
    /// API keys por usuario o cuenta de servicio
    #[command(subcommand, name = "apikey")]
    ApiKey(ApiKeyCommand),
    /// Usuarios: crear, restablecer contraseña, cambiar rol, listar
    #[command(subcommand)]
    User(UserCommand),
    /// Claves VAPID para notificaciones push
    #[command(subcommand)]
    Vapid(VapidCommand),
    /// Servicio systemd: instalar, desinstalar, estado, reiniciar
    #[command(subcommand)]
    Service(ServiceCommand),
    /// Importa los datos de una instalación v0.1.x (Next.js + Prisma) en esta instalación
    #[command(
        name = "migrate-from-v0",
        long_about = "Importa todos los datos de una base de Kimeku v0.1.x (Next.js + Prisma) en la base de la 0.2 configurada.\n\n\
        - La base de la v0 (--from) solo se lee, en una transacción de solo lectura.\n\
        - La importación es una sola transacción: si algo falla no queda nada a medias. --dry-run lo valida todo y lo deshace.\n\
        - La base de la 0.2 debe estar recién creada: solo se admite la organización y los usuarios de `kimeku setup` \
        (un usuario de la v0 con el mismo email se fusiona con la cuenta existente). Si no hay organización se crea una (--org-name).\n\
        - Se conservan los ids, las contraseñas (bcrypt) y las API keys `dia_...`; el servidor las actualiza al primer uso.\n\
        - Los secretos cifrados de la v0 (enc:v1) se copian tal cual: configura KIMEKU_LEGACY_ENCRYPTION_KEY y ejecuta `kimeku secrets reencrypt`.\n\
        - Los adjuntos se copian desde --uploads-dir (el UPLOAD_DIR de la v0) con su tipo verificado; los que faltan o no se permiten se reportan.\n\
        - Los flows se convierten a los nodos de la 0.2; los que no pasan la validación se importan inactivos.\n\n\
        Haz antes un respaldo de la base de la 0.2 (kimeku db backup) y detén el servidor.",
        after_help = "Ejemplos:\n  kimeku migrate-from-v0 --from postgresql://kimeku@localhost/kimeku_v0 --uploads-dir /srv/kimeku-v0/uploads --dry-run\n  kimeku migrate-from-v0 --from postgresql://kimeku@localhost/kimeku_v0 --uploads-dir /srv/kimeku-v0/uploads --yes"
    )]
    MigrateFromV0(MigrateFromV0Args),
    /// Muestra la configuración efectiva (secretos ocultos)
    Config,
    /// Genera el autocompletado para tu shell
    Completions {
        /// Shell: bash, zsh, fish, elvish, powershell
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Imprime la especificación OpenAPI (JSON) sin base de datos
    #[command(hide = true)]
    Openapi,
}

/// Ajustes de configuración que se pueden pasar al crear kimeku.toml.
#[derive(Args, Debug, Default, Clone)]
pub struct ConfigOverrides {
    /// URL pública de Kimeku (ej: https://kimeku.miempresa.com)
    #[arg(long)]
    pub public_url: Option<String>,
    /// Dirección en la que escucha el servidor (por defecto 127.0.0.1)
    #[arg(long)]
    pub host: Option<String>,
    /// Puerto del servidor (por defecto 3000; si --public-url es local con puerto, ese puerto)
    #[arg(long)]
    pub port: Option<u16>,
    /// Servidor de PostgreSQL (por defecto: el de --admin-url o localhost)
    #[arg(long)]
    pub db_host: Option<String>,
    /// Puerto de PostgreSQL (por defecto: el de --admin-url o 5432)
    #[arg(long)]
    pub db_port: Option<u16>,
    /// Usuario (rol) de PostgreSQL de Kimeku (por defecto kimeku)
    #[arg(long)]
    pub db_user: Option<String>,
    /// Nombre de la base de datos (por defecto kimeku)
    #[arg(long)]
    pub db_name: Option<String>,
    /// Directorio de datos para archivos subidos (por defecto ./data)
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub struct SetupArgs {
    /// No preguntar: usar opciones, variables de entorno y valores por defecto (para automatización)
    #[arg(long, short = 'y')]
    pub yes: bool,
    /// URL de un superusuario de PostgreSQL para crear el rol y la base (no se guarda)
    #[arg(long, env = "KIMEKU_SETUP_ADMIN_URL", hide_env_values = true)]
    pub admin_url: Option<String>,
    /// Con --admin-url: si el rol ya existe y secrets.env no tiene su contraseña, asignarle una nueva
    #[arg(long, requires = "admin_url")]
    pub reset_db_password: bool,
    #[command(flatten)]
    pub cfg: ConfigOverrides,
    /// Email del primer administrador
    #[arg(long, env = "KIMEKU_SETUP_ADMIN_EMAIL")]
    pub admin_email: Option<String>,
    /// Nombre del primer administrador
    #[arg(long)]
    pub admin_name: Option<String>,
    /// Nombre de la organización
    #[arg(long)]
    pub org_name: Option<String>,
    /// Crear otro administrador aunque ya exista uno
    #[arg(long)]
    pub add_admin: bool,
}

#[derive(Args, Debug)]
pub struct MigrateFromV0Args {
    /// URL de PostgreSQL de la base de la v0.1.x (solo se lee)
    #[arg(long, env = "KIMEKU_V0_DATABASE_URL", hide_env_values = true)]
    pub from: String,
    /// Directorio de archivos subidos de la v0 (su UPLOAD_DIR, por defecto ./uploads); sin él no se importan los adjuntos
    #[arg(long)]
    pub uploads_dir: Option<PathBuf>,
    /// Valida y muestra lo que se importaría, sin guardar nada
    #[arg(long)]
    pub dry_run: bool,
    /// No pedir confirmación
    #[arg(long, short = 'y')]
    pub yes: bool,
    /// Nombre de la organización si la base de la 0.2 aún no tiene una
    #[arg(long)]
    pub org_name: Option<String>,
}

#[derive(Args, Debug)]
pub struct InitArgs {
    /// Sobrescribir archivos existentes (se guarda una copia <archivo>.bak-<fecha>)
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub cfg: ConfigOverrides,
}

#[derive(Args, Debug)]
pub struct StartArgs {
    /// Aplicar migraciones pendientes antes de arrancar (haz un respaldo antes: kimeku db backup)
    #[arg(long)]
    pub migrate: bool,
}

#[derive(Subcommand, Debug)]
pub enum DbCommand {
    /// Crea el rol y la base de datos de Kimeku con una contraseña aleatoria (requiere superusuario)
    Create {
        /// URL de un superusuario de PostgreSQL (no se guarda)
        #[arg(long, env = "KIMEKU_SETUP_ADMIN_URL", hide_env_values = true)]
        admin_url: Option<String>,
        /// Si el rol ya existe y secrets.env no tiene su contraseña, asignarle una nueva
        #[arg(long)]
        reset_password: bool,
    },
    /// Valida los requisitos de PostgreSQL (versión, UTF-8, permisos, extensiones)
    Check,
    /// Aplica las migraciones pendientes (valida los requisitos antes)
    Migrate,
    /// Lista las migraciones y si están aplicadas
    Status,
    /// Respaldo con pg_dump (formato custom, archivo con permisos 0600)
    Backup {
        /// Archivo de salida (por defecto: kimeku-<fecha>.dump)
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Restaura un respaldo con pg_restore (¡reemplaza los datos actuales!)
    Restore {
        /// Archivo creado con `kimeku db backup`
        file: PathBuf,
        /// Confirmar sin preguntar
        #[arg(long, short = 'y')]
        yes: bool,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum SecretFormatArg {
    Hex,
    Base64url,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum SecretName {
    /// Llavero de sesiones (KIMEKU_SESSION_KEYS)
    Session,
    /// Llavero de cifrado de tokens (KIMEKU_ENCRYPTION_KEYS)
    Encryption,
    /// Contraseña del usuario de base de datos (KIMEKU_DB_PASSWORD)
    Database,
}

#[derive(Subcommand, Debug)]
pub enum SecretsCommand {
    /// Imprime un secreto aleatorio (por defecto 128 caracteres hex = 512 bits)
    Generate {
        /// Longitud en caracteres (32 a 1024)
        #[arg(long, short, default_value_t = 128)]
        length: usize,
        /// Formato: hex o base64url
        #[arg(long, short, value_enum, default_value_t = SecretFormatArg::Hex)]
        format: SecretFormatArg,
    },
    /// Lista los secretos configurados (valores ocultos)
    List,
    /// Rota uno o todos los secretos, con copia de seguridad de secrets.env
    #[command(
        long_about = "Rota uno o todos los secretos. Antes de escribir guarda secrets.env.bak-<fecha> (0600).\n\n\
        - session: agrega una clave nueva que firma; las anteriores siguen verificando (se conservan como máximo 3). \
        Con --force se reemplazan todas: se cierran todas las sesiones.\n\
        - encryption: agrega una clave de cifrado nueva (la activa). Luego ejecuta `kimeku secrets reencrypt`.\n\
        - database: genera una contraseña nueva, la aplica en PostgreSQL (ALTER ROLE) y la guarda.\n\n\
        Los cambios se aplican al reiniciar el servidor (--restart lo hace si el servicio systemd existe).",
        after_help = "Rotación completa de la clave de cifrado:\n  kimeku secrets rotate encryption --restart\n  kimeku secrets reencrypt --restart"
    )]
    Rotate {
        #[arg(value_enum, required_unless_present = "all")]
        name: Option<SecretName>,
        /// Rotar todos
        #[arg(long, conflicts_with = "name")]
        all: bool,
        /// Invalida al instante las claves de sesión anteriores (cierra todas las sesiones). Úsalo si un secreto se filtró
        #[arg(long)]
        force: bool,
        /// Reinicia el servicio systemd tras rotar
        #[arg(long)]
        restart: bool,
    },
    /// Recifra los datos con la clave de cifrado activa y retira las claves viejas
    #[command(
        long_about = "Recifra todas las columnas cifradas (tokens OAuth y secretos de webhooks) con la clave activa, \
        en una sola transacción, y después quita las claves anteriores de secrets.env.\n\n\
        Ejecútalo después de `kimeku secrets rotate encryption` y de reiniciar el servidor, para que \
        el servidor en marcha ya conozca la clave nueva."
    )]
    Reencrypt {
        /// Reinicia el servicio systemd al terminar
        #[arg(long)]
        restart: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ApiKeyCommand {
    /// Crea una API key y la muestra UNA sola vez
    #[command(
        after_help = "Ejemplos:\n  kimeku apikey create --user ana@miempresa.com --name \"CI\" --scopes read:processes,write:bitacora --expires 90d\n  kimeku apikey create --service integracion-erp --name erp --scopes read:processes\n\nScopes: read:processes, write:processes, read:bitacora, write:bitacora, read:historial, write:historial,\n        read:todos, write:todos, read:flows, write:flows, execute:flows, read:files, write:files, admin"
    )]
    Create {
        /// Email del usuario dueño de la clave
        #[arg(long, conflicts_with = "service", required_unless_present = "service")]
        user: Option<String>,
        /// Crea (o usa) una cuenta de servicio con este nombre
        #[arg(long)]
        service: Option<String>,
        /// Nombre descriptivo de la clave
        #[arg(long)]
        name: String,
        /// Scopes separados por coma (ej: read:processes,write:bitacora)
        #[arg(long, value_delimiter = ',', required = true)]
        scopes: Vec<String>,
        /// Caducidad, ej: 30d, 12h, 90d
        #[arg(long)]
        expires: Option<String>,
    },
    /// Lista las API keys (sin mostrar secretos)
    List {
        /// Solo las de este usuario (email)
        #[arg(long)]
        user: Option<String>,
    },
    /// Revoca una API key por su prefijo (kmk_xxxxxxxx)
    Revoke { prefix: String },
}

#[derive(Subcommand, Debug)]
pub enum UserCommand {
    /// Crea un usuario (pide la contraseña dos veces, sin mostrarla)
    Create {
        #[arg(long)]
        email: String,
        #[arg(long)]
        name: String,
        /// Rol: ADMIN, EDITOR, VIEWER
        #[arg(long, default_value = "VIEWER")]
        role: String,
        /// Leer la contraseña de la entrada estándar (una línea), para scripts
        #[arg(long)]
        password_stdin: bool,
    },
    /// Restablece la contraseña de un usuario y cierra todas sus sesiones
    ResetPassword {
        email: String,
        /// Leer la contraseña de la entrada estándar (una línea), para scripts
        #[arg(long)]
        password_stdin: bool,
    },
    /// Cambia el rol de un usuario (no se puede quitar el último ADMIN)
    SetRole {
        email: String,
        /// ADMIN, EDITOR o VIEWER
        role: String,
    },
    /// Lista los usuarios
    List,
}

#[derive(Subcommand, Debug)]
pub enum VapidCommand {
    /// Genera un par de claves VAPID (P-256) y las guarda en secrets.env
    Generate {
        /// Reemplazar las existentes (los usuarios deberán volver a aceptar notificaciones)
        #[arg(long)]
        force: bool,
        /// Contacto para los servicios push: mailto:admin@miempresa.com o https://... (por defecto la URL pública si es https)
        #[arg(long)]
        subject: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum ServiceCommand {
    /// Instala, habilita y arranca el servicio systemd `kimeku` (requiere root)
    Install {
        /// Usuario del sistema con el que corre el servicio
        #[arg(long, default_value = "kimeku")]
        user: String,
        /// Ruta del archivo de unidad (para pruebas; no ejecuta systemctl)
        #[arg(long, hide = true)]
        unit_path: Option<PathBuf>,
    },
    /// Detiene, deshabilita y elimina el servicio (requiere root)
    Uninstall {
        /// Ruta del archivo de unidad (para pruebas; no ejecuta systemctl)
        #[arg(long, hide = true)]
        unit_path: Option<PathBuf>,
    },
    /// Estado del servicio
    Status,
    /// Reinicia el servicio (requiere root)
    Restart,
}
