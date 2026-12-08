use std::collections::BTreeMap;

use anyhow::Result;

use crate::{
    store::Store,
    template::{Entry, Shell, Variable},
};

const EXAMPLE: &str = include_str!("../COMANDOS_example.md");
const PROJECT: &str = "Lyric Voice Sync · Ejemplo";

pub fn import_example(store: &mut Store) -> Result<usize> {
    store.import(&examples())
}

fn examples() -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut category = "";
    let mut block = None::<String>;
    let mut block_number = 0;
    for line in EXAMPLE.lines() {
        if line == "\x60\x60\x60" && block.is_some() {
            let command = block.take().unwrap();
            block_number += 1;
            if block_number == 1 {
                entries.push(entry(category, "Compilar el APK de Android", command.trim_end(),
                    "Genera los archivos de Android y compila la versión release con la arquitectura elegida."));
            } else {
                for (command, title, description) in [
                    (
                        command.lines().next().unwrap(),
                        "Instalar el APK",
                        "Instala el APK release en el dispositivo elegido.",
                    ),
                    (
                        command.lines().nth(1).unwrap(),
                        "Ver el APK generado",
                        "Muestra la ruta, tamaño y fecha del APK release.",
                    ),
                ] {
                    entries.push(entry(category, title, command, description));
                }
            }
        } else if let Some(block) = &mut block {
            block.push_str(line);
            block.push('\n');
        } else if let Some(heading) = line.strip_prefix("## ") {
            category = heading;
        } else if line == "\x60\x60\x60powershell" {
            block = Some(String::new());
        } else if let Some(cells) = line.strip_prefix("| \x60") {
            if let Some((command, description)) = cells.split_once("\x60 | ") {
                entries.push(entry(
                    category,
                    command,
                    command,
                    description.trim_end_matches(" |"),
                ));
            }
        } else if line.contains("Get-NetTCPConnection") {
            entries.push(entry(
                category,
                "Ver el proceso que escucha en el puerto de Metro",
                "Get-NetTCPConnection -LocalPort 8081 -State Listen",
                "Identifica el proceso que escucha en el puerto antes de reiniciar Metro.",
            ));
        }
    }
    entries
}

fn entry(category: &str, title: &str, source: &str, description: &str) -> Entry {
    let mut variables = BTreeMap::from([(
        "project_root".into(),
        Variable {
            label: "Carpeta de Lyric Voice Sync".into(),
            ..Variable::default()
        },
    )]);
    let mut command = source.to_owned();
    for (needle, replacement, name, label, default, choices) in [
        (
            "SERIAL",
            "{{serial}}",
            "serial",
            "Dispositivo ADB",
            "emulator-5554",
            &[][..],
        ),
        (
            "emulator-5554",
            "{{serial}}",
            "serial",
            "Dispositivo ADB",
            "emulator-5554",
            &[][..],
        ),
        (
            "8081",
            "{{port:raw}}",
            "port",
            "Puerto de Metro",
            "8081",
            &[][..],
        ),
        (
            "v0.0.1-beta",
            "{{tag}}",
            "tag",
            "Etiqueta Git",
            "v0.0.1-beta",
            &[][..],
        ),
        (
            "codex/analisis-cancion-desde-audio",
            "{{branch}}",
            "branch",
            "Rama Git",
            "codex/analisis-cancion-desde-audio",
            &[][..],
        ),
        (
            "\"Descripción del cambio\"",
            "{{message}}",
            "message",
            "Mensaje del commit",
            "Descripción del cambio",
            &[][..],
        ),
        (
            "arm64-v8a",
            "{{architecture:raw}}",
            "architecture",
            "Arquitectura Android",
            "arm64-v8a",
            &["arm64-v8a", "x86_64"][..],
        ),
        (
            r".\android\app\build\outputs\apk\release\app-release.apk",
            "{{apk}}",
            "apk",
            "Ruta del APK",
            r".\android\app\build\outputs\apk\release\app-release.apk",
            &[][..],
        ),
    ] {
        if command.contains(needle) {
            command = command.replace(needle, replacement);
            variables.insert(
                name.into(),
                Variable {
                    label: label.into(),
                    default: Some(default.into()),
                    choices: choices.iter().map(|choice| (*choice).into()).collect(),
                },
            );
        }
    }
    // The original source identifies each sample independently of its display name or template.
    let id = format!("lyric-example:{}", source.replace(['\r', '\n'], " "));
    Entry {
        id,
        project: PROJECT.into(),
        category: category.into(),
        title: title.into(),
        description: description.into(),
        shell: Shell::Powershell,
        command,
        cwd: "{{project_root}}".into(),
        template: true,
        variables,
        tags: Vec::new(),
    }
}
