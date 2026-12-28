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
                  Requiere PostgreSQL 18 o superior (recomendado 19). Solo Linux por ahora.",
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
    Setup(SetupArgs),
    /// Crea kimeku.toml y secrets.env con secretos generados (sin tocar la base de datos)
    Init(InitArgs),
    /// Diagnóstico completo: sistema, configuración, secretos, PostgreSQL y migraciones
    Doctor,
    /// Arranca el servidor (se detiene si faltan requisitos o hay migraciones pendientes)
    Start(StartArgs),
    /// Base de datos: crear, migrar, estado, respaldo y restauración
    #[command(subcommand)]
    Db(DbCommand),
    /// Secretos: generar, listar, rotar y recifrar
    #[command(subcommand)]
    Secrets(SecretsCommand),
    /// API keys por usuario o cuenta de servicio
    #[command(subcommand, name = "apikey")]
    ApiKey(ApiKeyCommand),
    /// Usuarios: crear, restablecer contraseña, cambiar rol
    #[command(subcommand)]
    User(UserCommand),
    /// Claves VAPID para notificaciones push
    #[command(subcommand)]
    Vapid(VapidCommand),
    /// Servicio systemd: instalar, desinstalar, estado
    #[command(subcommand)]
    Service(ServiceCommand),
    /// Muestra la configuración efectiva (secretos ocultos)
    Config,
    /// Genera el autocompletado para tu shell
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
}

#[derive(Args, Debug)]
pub struct SetupArgs {
    /// No preguntar: usar valores por defecto y variables de entorno (para automatización)
    #[arg(long, short = 'y')]
    pub yes: bool,
    /// URL de un superusuario de PostgreSQL para crear el rol y la base (no se guarda)
    #[arg(long, env = "KIMEKU_SETUP_ADMIN_URL", hide_env_values = true)]
    pub admin_url: Option<String>,
    /// URL pública de Kimeku (ej: https://kimeku.miempresa.com)
    #[arg(long)]
    pub public_url: Option<String>,
    /// Email del primer administrador
    #[arg(long)]
    pub admin_email: Option<String>,
    /// Nombre del primer administrador
    #[arg(long)]
    pub admin_name: Option<String>,
    /// Nombre de la organización
    #[arg(long)]
    pub org_name: Option<String>,
}

#[derive(Args, Debug)]
pub struct InitArgs {
    /// Sobrescribir archivos existentes (se guarda una copia de seguridad)
    #[arg(long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct StartArgs {
    /// Aplicar migraciones pendientes antes de arrancar (con respaldo previo recomendado)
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
    },
    /// Valida los requisitos de PostgreSQL (versión, UTF-8, permisos, extensiones)
    Check,
    /// Aplica las migraciones pendientes
    Migrate,
    /// Lista las migraciones y si están aplicadas
    Status,
    /// Respaldo con pg_dump (formato custom)
    Backup {
        /// Archivo de salida (por defecto: kimeku-<fecha>.dump)
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Restaura un respaldo con pg_restore (¡reemplaza los datos actuales!)
    Restore {
        file: PathBuf,
        /// Confirmar sin preguntar
        #[arg(long)]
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
        #[arg(long, short, default_value_t = 128)]
        length: usize,
        #[arg(long, short, value_enum, default_value_t = SecretFormatArg::Hex)]
        format: SecretFormatArg,
    },
    /// Lista los secretos configurados (valores ocultos)
    List,
    /// Rota uno o todos los secretos, con copia de seguridad de secrets.env
    Rotate {
        #[arg(value_enum, required_unless_present = "all")]
        name: Option<SecretName>,
        /// Rotar todos
        #[arg(long, conflicts_with = "name")]
        all: bool,
        /// Invalida al instante las claves anteriores (cierra todas las sesiones). Úsalo si un secreto se filtró
        #[arg(long)]
        force: bool,
        /// Reinicia el servicio systemd tras rotar
        #[arg(long)]
        restart: bool,
    },
    /// Recifra los datos con la clave de cifrado activa y retira las claves viejas
    Reencrypt,
}

#[derive(Subcommand, Debug)]
pub enum ApiKeyCommand {
    /// Crea una API key y la muestra UNA sola vez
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
        #[arg(long)]
        user: Option<String>,
    },
    /// Revoca una API key por su prefijo
    Revoke { prefix: String },
}

#[derive(Subcommand, Debug)]
pub enum UserCommand {
    /// Crea un usuario (pide la contraseña de forma segura)
    Create {
        #[arg(long)]
        email: String,
        #[arg(long)]
        name: String,
        /// Rol: ADMIN, EDITOR, VIEWER
        #[arg(long, default_value = "VIEWER")]
        role: String,
    },
    /// Restablece la contraseña de un usuario y cierra sus sesiones
    ResetPassword { email: String },
    /// Cambia el rol de un usuario
    SetRole { email: String, role: String },
    /// Lista los usuarios
    List,
}

#[derive(Subcommand, Debug)]
pub enum VapidCommand {
    /// Genera un par de claves VAPID y las guarda en secrets.env
    Generate {
        /// Reemplazar las existentes (los usuarios deberán volver a aceptar notificaciones)
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ServiceCommand {
    /// Instala y habilita el servicio systemd `kimeku`
    Install {
        /// Usuario del sistema con el que corre el servicio
        #[arg(long, default_value = "kimeku")]
        user: String,
    },
    /// Detiene y elimina el servicio
    Uninstall,
    /// Estado del servicio
    Status,
    /// Reinicia el servicio
    Restart,
}
