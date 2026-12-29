use tokio::process::Command;

#[derive(Debug)]
pub struct ShellOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Default)]
pub struct LocalShellAdaptor {
    pub cwd: Option<String>,
}

impl LocalShellAdaptor {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_cli_output(
        &self,
        command: &str,
    ) -> std::io::Result<ShellOutput> {

        let command = command.replace("_BR_", "\n");

        let mut process = Command::new("/bin/sh");

        process.arg("-c").arg(command);

        if let Some(cwd) = &self.cwd {
            process.current_dir(cwd);
        }

        let output = process.output().await?;

        Ok(ShellOutput {
            stdout: String::from_utf8_lossy(
                &output.stdout
            ).into_owned(),

            stderr: String::from_utf8_lossy(
                &output.stderr
            ).into_owned(),

            exit_code: output.status.code(),
        })
    }
}
