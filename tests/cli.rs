#![cfg(windows)]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

use serde_json::{Value, json};
use uuid::Uuid;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("cli test {}", Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cmdh"))
            .args(args)
            .env("COMMAND_HELPER_DB", self.0.join("catalog.sqlite3"))
            .current_dir(&self.0)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Output {
        let result = self.cli(args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_slice(&self.ok(args).stdout).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        for name in ["entry.json", "catalog.sqlite3", "script.ps1"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn capture_preserves_repeated_failures_and_original_commands() {
    let sandbox = Sandbox::new();
    let command = "Write-Output '{{literal}}'; exit 7";
    for _ in 0..2 {
        let result = sandbox.cli(&[
            "capture",
            "--project",
            "Pruebas",
            "--category",
            "Verificación",
            "--command",
            command,
        ]);
        assert_eq!(
            result.status.code(),
            Some(7),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(String::from_utf8_lossy(&result.stdout).contains("{{literal}}"));
    }

    let entries = sandbox.json(&["list"]);
    assert_eq!(entries.as_array().unwrap().len(), 1);
    let id = entries[0]["id"].as_str().unwrap();
    let mut entry = entries[0].clone();
    entry["title"] = json!("Nuevo título");
    entry["command"] = json!("exit 0");
    fs::write(sandbox.0.join("entry.json"), entry.to_string()).unwrap();
    sandbox.ok(&["put", "entry.json"]);
    let preview = sandbox.json(&["preview", id]);
    assert_eq!(preview["command"], "exit 0");

    let runs = sandbox.json(&["history"]);
    assert_eq!(runs.as_array().unwrap().len(), 2);
    for run in runs.as_array().unwrap() {
        assert_eq!(run["entry_id"], id);
        assert_eq!(run["resolved"]["command"], command);
        assert_eq!(run["exit_code"], 7);
        assert_eq!(run["status"], "failed");
    }
}

#[test]
fn template_keeps_paths_and_powershell_literals_intact() {
    let sandbox = Sandbox::new();
    let template = json!({
        "id": "local:test", "project": "Local", "category": "Verificación", "title": "Ver un valor",
        "command": "[Console]::OutputEncoding = [Text.UTF8Encoding]::new(); Write-Output {{value}}",
        "cwd": "{{project_root}}",
        "variables": { "project_root": {}, "value": {} }
    });
    fs::write(sandbox.0.join("entry.json"), template.to_string()).unwrap();
    sandbox.ok(&["put", "entry.json"]);
    let value = "O'Brien ‘espacio’ & $env:PATH; {{project_root}}";
    let assignment = format!("value={value}");
    let folder = format!("project_root={}", sandbox.0.display());
    let preview = sandbox.json(&[
        "preview",
        "local:test",
        "--var",
        &folder,
        "--var",
        &assignment,
    ]);
    assert_eq!(preview["cwd"], sandbox.0.to_str().unwrap());
    let output = sandbox.ok(&["run", "local:test", "--var", &folder, "--var", &assignment]);
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim_end(), value);
}

#[test]
fn demo_import_is_repeatable_and_categorized() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["import-example"]);
    sandbox.ok(&["import-example"]);
    let entries = sandbox.json(&["list"]);
    assert_eq!(entries.as_array().unwrap().len(), 38);
    let packaging = sandbox.json(&["list", "--category", "Empaquetar e instalar"]);
    assert_eq!(packaging.as_array().unwrap().len(), 3);
}

#[test]
fn desktop_worker_executes_the_snapshot_once() {
    let sandbox = Sandbox::new();
    let script = "Write-Output primera\nWrite-Output segunda\nexit 4\n";
    fs::write(sandbox.0.join("script.ps1"), script).unwrap();
    let recorded = sandbox.json(&[
        "record",
        "--project",
        "Local",
        "--category",
        "Verificación",
        "--command-file",
        "script.ps1",
        "--exit-code",
        "-1",
    ]);
    let recorded_id = recorded["run_id"].as_i64().unwrap();
    let db = rusqlite::Connection::open(sandbox.0.join("catalog.sqlite3")).unwrap();
    db.execute(
        "INSERT INTO runs (entry_id, project, category, title, resolved, started_at, status)
         SELECT entry_id, project, category, title, resolved, started_at, 'pending'
         FROM runs WHERE id = ?1",
        [recorded_id],
    )
    .unwrap();
    let pending = db.last_insert_rowid().to_string();
    let result = sandbox.cli(&["gui-run", &pending]);
    assert_eq!(result.status.code(), Some(4));
    let repeated = sandbox.cli(&["gui-run", &pending]);
    assert!(!repeated.status.success());
    let runs = sandbox.json(&["history"]);
    assert_eq!(runs[0]["exit_code"], 4);
    assert_eq!(runs[0]["resolved"]["command"], script);
    assert_eq!(runs[1]["exit_code"], -1);
}

#[test]
fn reusable_console_worker_runs_queued_commands_in_order() {
    let sandbox = Sandbox::new();
    let db_path = sandbox.0.join("catalog.sqlite3");
    let first = sandbox.json(&[
        "record",
        "--project",
        "Local",
        "--category",
        "Verificación",
        "--command",
        "Set-Content -LiteralPath script.ps1 -Value primero",
    ]);
    let second = sandbox.json(&[
        "record",
        "--project",
        "Local",
        "--category",
        "Verificación",
        "--command",
        "Add-Content -LiteralPath script.ps1 -Value segundo",
    ]);
    let first = first["run_id"].as_i64().unwrap();
    let second = second["run_id"].as_i64().unwrap();
    let db = rusqlite::Connection::open(&db_path).unwrap();
    db.busy_timeout(std::time::Duration::from_secs(2)).unwrap();
    db.execute(
        "UPDATE runs SET status = 'pending' WHERE id IN (?1, ?2)",
        [first, second],
    )
    .unwrap();
    db.execute("INSERT INTO console_queue VALUES (?1, ?2)", [second, first])
        .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_cmdh"))
        .args(["gui-run", &first.to_string(), "--console", "reuse"])
        .env("COMMAND_HELPER_DB", &db_path)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let completed = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        db.query_row(
            "SELECT status = 'success' FROM runs WHERE id = ?1",
            [second],
            |row| row.get::<_, bool>(0),
        )
        .unwrap_or(false)
    });
    let _ = child.kill();
    let _ = child.wait();
    assert!(completed, "el segundo comando quedó pendiente");
    let output = fs::read_to_string(sandbox.0.join("script.ps1")).unwrap();
    assert_eq!(output.lines().collect::<Vec<_>>(), ["primero", "segundo"]);
}
