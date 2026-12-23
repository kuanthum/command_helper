use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use command_helper::{
    execution::{ConsoleMode, execute},
    import_example,
    store::{Store, data_path},
    template::{Entry, Resolved, Shell, validate_command},
};
use serde::Serialize;

#[derive(Parser)]
#[command(about = "Registra y organiza los comandos de desarrollo", version)]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Registra el comando antes de ejecutarlo y conserva el código de salida.
    Capture(CommandArgs),
    /// Registra un comando ejecutado en otra sesión o herramienta.
    Record {
        #[command(flatten)]
        input: CommandArgs,
        #[arg(long, allow_hyphen_values = true)]
        exit_code: Option<i32>,
    },
    /// Crea o actualiza una entrada a partir de JSON. Usa - para stdin.
    Put { file: PathBuf },
    /// Devuelve las entradas como JSON.
    List {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        category: Option<String>,
    },
    /// Devuelve la entrada completa como JSON.
    Show { id: String },
    /// Muestra el comando y directorio resueltos como JSON.
    Preview {
        id: String,
        #[command(flatten)]
        overrides: Overrides,
    },
    /// Ejecuta una entrada del catálogo y la registra.
    Run {
        id: String,
        #[command(flatten)]
        overrides: Overrides,
    },
    /// Devuelve las ejecuciones más recientes como JSON.
    History {
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        project: Option<String>,
    },
    /// Importa los comandos de COMANDOS_example.md.
    ImportExample,
    /// Muestra la ruta a la base de datos local.
    DataPath,
    #[command(hide = true)]
    GuiRun {
        id: i64,
        #[arg(long, value_enum, default_value = "pause")]
        console: ConsoleMode,
    },
}

#[derive(Args)]
#[group(skip)]
struct CommandArgs {
    #[arg(long, required = true)]
    project: String,
    #[arg(long, required = true)]
    category: String,
    #[arg(long)]
    id: Option<String>,
    #[arg(long)]
    title: Option<String>,
    #[arg(long, default_value = "")]
    description: String,
    #[arg(long, value_enum, default_value_t = Shell::Powershell)]
    shell: Shell,
    #[arg(long)]
    cwd: Option<PathBuf>,
    #[arg(
        long,
        required_unless_present = "command_file",
        conflicts_with = "command_file"
    )]
    command: Option<String>,
    /// Lee el comando completo desde un archivo UTF-8 o stdin (-).
    #[arg(long)]
    command_file: Option<PathBuf>,
}

impl CommandArgs {
    fn into_entry(self) -> Result<Entry> {
        let command = match (self.command, self.command_file) {
            (Some(command), None) => command,
            (None, Some(file)) => read_text(&file)?,
            _ => anyhow::bail!("Indicá --command o --command-file"),
        };
        validate_command(self.shell, &command)?;
        let cwd = absolute(self.cwd.as_deref().unwrap_or(Path::new(".")))?;
        let title = self.title.unwrap_or_else(|| {
            command
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or_default()
                .trim()
                .chars()
                .take(110)
                .collect()
        });
        Ok(Entry {
            id: self.id.unwrap_or_default(),
            project: self.project,
            category: self.category,
            title,
            description: self.description,
            shell: self.shell,
            command,
            cwd,
            template: false,
            variables: BTreeMap::new(),
            tags: Vec::new(),
        })
    }
}

#[derive(Args)]
struct Overrides {
    #[arg(long)]
    cwd: Option<String>,
    /// Define una variable. Se puede repetir.
    #[arg(long = "var", value_name = "NOMBRE=VALOR", value_parser = parse_assignment)]
    values: Vec<(String, String)>,
}

impl Overrides {
    fn render(self, entry: &Entry) -> Result<Resolved> {
        let values = self.values.into_iter().collect();
        let mut resolved = entry.render(self.cwd.as_deref(), &values)?;
        resolved.cwd = absolute(Path::new(&resolved.cwd))?;
        Ok(resolved)
    }
}

fn parse_assignment(value: &str) -> Result<(String, String), String> {
    value
        .split_once('=')
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .ok_or_else(|| "Usá NOMBRE=VALOR".into())
}

fn absolute(path: &Path) -> Result<String> {
    std::path::absolute(path)?
        .into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("El directorio debe ser Unicode"))
}

fn read_text(path: &Path) -> Result<String> {
    let content = if path == Path::new("-") {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        input
    } else {
        fs::read_to_string(path).with_context(|| format!("No se pudo leer {}", path.display()))?
    };
    Ok(content
        .strip_prefix('\u{feff}')
        .unwrap_or(&content)
        .to_owned())
}

fn print_json(value: &impl Serialize) -> Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer_pretty(&mut output, value)?;
    writeln!(output)?;
    Ok(())
}

fn remember(store: &mut Store, input: CommandArgs) -> Result<(Entry, Resolved)> {
    let candidate = input.into_entry()?;
    let resolved = candidate.render(None, &BTreeMap::new())?;
    Ok((store.remember(candidate)?, resolved))
}

fn dispatch(action: Action) -> Result<i32> {
    if matches!(action, Action::DataPath) {
        println!("{}", data_path()?.display());
        return Ok(0);
    }
    let mut store = Store::open()?;
    match action {
        Action::Capture(input) => {
            let (entry, resolved) = remember(&mut store, input)?;
            let run = store.start(&entry, &resolved, false)?;
            return execute(&store, run, &resolved);
        }
        Action::Record { input, exit_code } => {
            let (entry, resolved) = remember(&mut store, input)?;
            let run_id = store.record(&entry, &resolved, exit_code)?;
            print_json(&serde_json::json!({ "id": entry.id, "run_id": run_id }))?;
        }
        Action::Put { file } => {
            let entry: Entry = serde_json::from_str(&read_text(&file)?)?;
            store.put(&entry)?;
            print_json(&entry)?;
        }
        Action::List { project, category } => {
            let entries: Vec<_> = store
                .entries()?
                .into_iter()
                .filter(|entry| {
                    project.as_ref().is_none_or(|value| &entry.project == value)
                        && category
                            .as_ref()
                            .is_none_or(|value| &entry.category == value)
                })
                .collect();
            print_json(&entries)?;
        }
        Action::Show { id } => print_json(&store.get(&id)?)?,
        Action::Preview { id, overrides } => print_json(&overrides.render(&store.get(&id)?)?)?,
        Action::Run { id, overrides } => {
            let entry = store.get(&id)?;
            let resolved = overrides.render(&entry)?;
            let run = store.start(&entry, &resolved, false)?;
            return execute(&store, run, &resolved);
        }
        Action::History { limit, project } => {
            print_json(&store.history(limit.min(i64::MAX as usize), project.as_deref())?)?;
        }
        Action::ImportExample => println!("Comandos importados: {}", import_example(&mut store)?),
        Action::GuiRun { id, console } => {
            if matches!(console, ConsoleMode::Reuse) {
                execute_console_run(&store, id)?;
                loop {
                    println!("Listo. Elegí otro comando en el catálogo y pulsá Ejecutar.");
                    let next = loop {
                        if let Some(next) = store.next_console_run(id)? {
                            break next;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    };
                    execute_console_run(&store, next)?;
                    store.clear_console_run(next)?;
                }
            }
            let run = store.claim(id)?;
            println!(
                "{} / {} / {}\n\n{}\n",
                run.project, run.category, run.title, run.resolved.command
            );
            let result = execute(&store, run.id, &run.resolved);
            match &result {
                Ok(code) => println!("\nCódigo de salida: {code}"),
                Err(error) => eprintln!("\n{error:#}"),
            }
            match console {
                ConsoleMode::Interactive => {
                    println!(
                        "Consola interactiva en {}. Escribí exit para salir.",
                        run.resolved.cwd
                    );
                    let mut shell = Command::new(run.resolved.shell.executable());
                    shell.current_dir(&run.resolved.cwd);
                    if matches!(run.resolved.shell, Shell::Bash) {
                        shell.arg("-i");
                    }
                    if let Err(error) = shell.status() {
                        eprintln!("No se pudo abrir el shell interactivo: {error}");
                        wait_to_close()?;
                    }
                }
                ConsoleMode::Pause => wait_to_close()?,
                ConsoleMode::Close | ConsoleMode::Warp => {}
                ConsoleMode::Reuse => unreachable!(),
            }
            return result;
        }
        Action::DataPath => unreachable!(),
    }
    Ok(0)
}

fn execute_console_run(store: &Store, id: i64) -> Result<()> {
    let run = store.claim(id)?;
    println!(
        "\n{} / {} / {}\n\n{}\n",
        run.project, run.category, run.title, run.resolved.command
    );
    match execute(store, run.id, &run.resolved) {
        Ok(code) => println!("\nCódigo de salida: {code}"),
        Err(error) => eprintln!("\n{error:#}"),
    }
    Ok(())
}

fn wait_to_close() -> Result<()> {
    print!("Presioná Enter para cerrar esta terminal.");
    io::stdout().flush()?;
    let _ = io::stdin().read_line(&mut String::new());
    Ok(())
}

fn main() {
    let code = match dispatch(Cli::parse().action) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("cmdh: {error:#}");
            1
        }
    };
    std::process::exit(code);
}
