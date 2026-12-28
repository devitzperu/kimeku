//! Implementación de los comandos.

use anyhow::bail;

use crate::cli::{Cli, Command};

pub async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Completions { shell } => {
            let mut cmd = <Cli as clap::CommandFactory>::command();
            clap_complete::generate(shell, &mut cmd, "kimeku", &mut std::io::stdout());
            Ok(())
        }
        Command::Secrets(crate::cli::SecretsCommand::Generate { length, format }) => {
            if !(32..=1024).contains(&length) {
                bail!("la longitud debe estar entre 32 y 1024 caracteres");
            }
            let fmt = match format {
                crate::cli::SecretFormatArg::Hex => kimeku_core::crypto::SecretFormat::Hex,
                crate::cli::SecretFormatArg::Base64url => {
                    kimeku_core::crypto::SecretFormat::Base64Url
                }
            };
            println!("{}", kimeku_core::crypto::generate_secret(length, fmt));
            Ok(())
        }
        other => bail!("comando aún no implementado: {other:?}"),
    }
}
