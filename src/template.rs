use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};

static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{([A-Za-z_][A-Za-z0-9_]*)(?::(raw|literal))?\}\}").unwrap());
static VARIABLE_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").unwrap());

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    #[default]
    Powershell,
    Pwsh,
    Cmd,
    Bash,
}

impl Shell {
    pub fn executable(self) -> &'static str {
        match self {
            Self::Powershell => "powershell.exe",
            Self::Pwsh => "pwsh",
            Self::Cmd => "cmd.exe",
            Self::Bash => "bash",
        }
    }

    fn quote(self, value: &str) -> Result<String> {
        match self {
            Self::Powershell | Self::Pwsh => Ok(format!(
                "'{}'",
                value
                    .replace('\'', "''")
                    .replace('‘', "‘‘")
                    .replace('’', "’’")
            )),
            Self::Bash => Ok(format!("'{}'", value.replace('\'', "'\\''"))),
            Self::Cmd => {
                bail!("cmd requiere :raw para los parámetros del comando")
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub choices: Vec<String>,
}

pub fn command_parameters(command: &str) -> BTreeMap<String, Variable> {
    PLACEHOLDER
        .captures_iter(command)
        .map(|capture| (capture[1].to_owned(), Variable::default()))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub project: String,
    pub category: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub shell: Shell,
    pub command: String,
    pub cwd: String,
    #[serde(default = "enabled")]
    pub template: bool,
    #[serde(default)]
    pub variables: BTreeMap<String, Variable>,
    #[serde(default)]
    pub tags: Vec<String>,
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolved {
    pub shell: Shell,
    pub command: String,
    pub cwd: String,
}

impl Entry {
    pub fn validate(&self) -> Result<()> {
        for (name, value) in [
            ("id", self.id.as_str()),
            ("proyecto", &self.project),
            ("categoría", &self.category),
            ("título", &self.title),
            ("comando", &self.command),
            ("directorio", &self.cwd),
        ] {
            ensure!(!value.trim().is_empty(), "Falta {name}");
            ensure!(!value.contains('\0'), "{name} contiene un carácter nulo");
        }
        if !self.template {
            ensure!(
                self.variables.is_empty(),
                "Las variables requieren una plantilla"
            );
            return validate_command(self.shell, &self.command);
        }
        let mut used = BTreeSet::new();
        for (source, is_command) in [(&self.command, true), (&self.cwd, false)] {
            for captures in PLACEHOLDER.captures_iter(source) {
                let name = captures.get(1).unwrap().as_str();
                ensure!(
                    self.variables.contains_key(name),
                    "Variable sin definir: {name}"
                );
                if is_command && self.shell == Shell::Cmd {
                    ensure!(
                        captures.get(2).is_some_and(|mode| mode.as_str() == "raw"),
                        "cmd requiere :raw para la variable {name}"
                    );
                }
                used.insert(name);
            }
        }
        for (name, variable) in &self.variables {
            ensure!(
                VARIABLE_NAME.is_match(name),
                "Nombre de variable inválido: {name}"
            );
            ensure!(used.contains(name.as_str()), "Variable sin usar: {name}");
            if let Some(value) = &variable.default {
                validate_value(name, variable, value)?;
            }
        }
        validate_command(self.shell, &self.command)
    }

    pub fn render(&self, cwd: Option<&str>, values: &BTreeMap<String, String>) -> Result<Resolved> {
        for name in values.keys() {
            ensure!(
                self.variables.contains_key(name),
                "Variable desconocida: {name}"
            );
        }
        let source_cwd = cwd.unwrap_or(&self.cwd);
        let (command, cwd) = if self.template {
            (
                self.expand(&self.command, values, true)?,
                self.expand(source_cwd, values, false)?,
            )
        } else {
            (self.command.clone(), source_cwd.to_owned())
        };
        ensure!(
            !cwd.trim().is_empty() && !cwd.contains('\0'),
            "Ingresá un directorio válido"
        );
        validate_command(self.shell, &command)?;
        Ok(Resolved {
            shell: self.shell,
            command,
            cwd,
        })
    }

    fn expand(
        &self,
        source: &str,
        values: &BTreeMap<String, String>,
        is_command: bool,
    ) -> Result<String> {
        let mut result = String::new();
        let mut end = 0;
        for captures in PLACEHOLDER.captures_iter(source) {
            let matched = captures.get(0).unwrap();
            let name = captures.get(1).unwrap().as_str();
            let variable = self
                .variables
                .get(name)
                .with_context(|| format!("Falta definir {name}"))?;
            let value = values
                .get(name)
                .or(variable.default.as_ref())
                .with_context(|| format!("Ingresá un valor para {name}"))?;
            validate_value(name, variable, value)?;
            result.push_str(&source[end..matched.start()]);
            let raw = captures.get(2).is_some_and(|mode| mode.as_str() == "raw");
            if is_command && !raw {
                result.push_str(&self.shell.quote(value)?);
            } else {
                result.push_str(value);
            }
            end = matched.end();
        }
        result.push_str(&source[end..]);
        Ok(result)
    }
}

fn validate_value(name: &str, variable: &Variable, value: &str) -> Result<()> {
    ensure!(!value.contains('\0'), "{name} contiene un carácter nulo");
    ensure!(
        variable.choices.is_empty() || variable.choices.iter().any(|choice| choice == value),
        "Valor inválido para {name}. Opciones: {}",
        variable.choices.join(", ")
    );
    Ok(())
}

pub fn validate_command(shell: Shell, command: &str) -> Result<()> {
    ensure!(
        !command.trim().is_empty() && !command.contains('\0'),
        "El comando está vacío o contiene un carácter nulo"
    );
    ensure!(
        shell != Shell::Cmd || !command.contains(['\r', '\n']),
        "cmd admite una sola línea"
    );
    Ok(())
}
