use crate::error::{ReportError, Result};
use std::{path::PathBuf, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

const DEFAULT_PROGRAM: &str = "weasyprint";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

/// Compiles rendered HTML into a PDF with the WeasyPrint command-line tool.
///
/// The compiler is optional: when `enabled` is false, or the binary is missing,
/// callers receive a `ReportError` and can keep the Markdown/HTML artifacts.
#[derive(Debug, Clone)]
pub struct PdfCompiler {
    program: String,
    enabled: bool,
    invoke_timeout: Duration,
}

impl Default for PdfCompiler {
    fn default() -> Self {
        Self {
            program: DEFAULT_PROGRAM.to_string(),
            enabled: true,
            invoke_timeout: DEFAULT_TIMEOUT,
        }
    }
}

impl PdfCompiler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ..Self::default()
        }
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }

    pub fn with_timeout(mut self, invoke_timeout: Duration) -> Self {
        self.invoke_timeout = invoke_timeout;
        self
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    /// Resolves the compiler from the environment.
    ///
    /// `PAPERS_PDF_REPORT=0|false|off|no` disables the step. Empty values are
    /// treated as unset so compose passthroughs cannot change behaviour.
    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let mut compiler = Self::default();
        match lookup("PAPERS_PDF_REPORT") {
            Some(value)
                if matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "off" | "no"
                ) =>
            {
                compiler.enabled = false;
            }
            _ => {}
        }
        if let Some(program) = lookup("PAPERS_WEASYPRINT_BIN")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            compiler.program = program;
        }
        compiler
    }

    /// Writes the HTML to a temporary file, runs WeasyPrint, and returns the PDF bytes.
    pub async fn compile(&self, html: &str) -> Result<Vec<u8>> {
        if !self.enabled {
            return Err(ReportError::Disabled);
        }
        let input = temp_path("findpapers-report", "html");
        let output = temp_path("findpapers-report", "pdf");
        let result = self.run(html, &input, &output).await;
        let cleanup = tokio::fs::remove_file(&input).await;
        let cleanup_output = tokio::fs::remove_file(&output).await;
        let pdf = result?;
        let _ = (cleanup, cleanup_output);
        Ok(pdf)
    }

    async fn run(&self, html: &str, input: &PathBuf, output: &PathBuf) -> Result<Vec<u8>> {
        let mut file = tokio::fs::File::create(input).await?;
        file.write_all(html.as_bytes()).await?;
        file.flush().await?;
        drop(file);

        let mut command = Command::new(&self.program);
        command
            .arg("--encoding")
            .arg("utf-8")
            .arg(input)
            .arg(output)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        let child = match timeout(self.invoke_timeout, command.output()).await {
            Ok(Ok(child)) => child,
            Ok(Err(error)) => {
                return Err(ReportError::Compiler {
                    program: self.program.clone(),
                    message: format!("could not start process: {error}"),
                });
            }
            Err(_) => {
                return Err(ReportError::Timeout {
                    program: self.program.clone(),
                    seconds: self.invoke_timeout.as_secs(),
                });
            }
        };
        if !child.status.success() {
            let message = decode(&child.stderr);
            let message = if message.trim().is_empty() {
                decode(&child.stdout)
            } else {
                message
            };
            return Err(ReportError::Compiler {
                program: self.program.clone(),
                message: format!(
                    "exit status {}: {}",
                    child
                        .status
                        .code()
                        .map_or_else(|| "signal".to_string(), |code| code.to_string()),
                    tail(message.trim(), 500)
                ),
            });
        }

        let pdf = tokio::fs::read(output).await?;
        if !pdf.starts_with(b"%PDF") {
            return Err(ReportError::EmptyOutput);
        }
        Ok(pdf)
    }
}

fn temp_path(prefix: &str, extension: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "{prefix}-{}-{nonce}.{extension}",
        std::process::id()
    ))
}

fn decode(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn tail(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_string();
    }
    let start = value.len() - limit;
    let index = value
        .char_indices()
        .find_map(|(index, _)| (index >= start).then_some(index))
        .unwrap_or(start);
    format!("…{}", &value[index..])
}
