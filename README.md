# Command Helper

Aplicación local en Rust para guardar, buscar y reutilizar los comandos de desarrollo. La ventana de Windows y la CLI de los agentes comparten una base SQLite y funcionan sin conexión una vez compiladas.

## Abrir la app

```powershell
cargo build --release --bins
.\target\release\command-helper.exe
```

Mantené `command-helper.exe` y `cmdh.exe` en la misma carpeta. En la app, elegí **Configurar agente** y seleccioná el directorio raíz del proyecto. La app guarda las rutas de la CLI, la base y el proyecto en `COMMAND_HELPER_AGENT.md`. Indicá al agente que lea ese archivo al iniciar el trabajo. Repetí la configuración si movés los ejecutables o cambiás de base.

- **Catálogo** agrupa por proyecto y categoría. La búsqueda incluye títulos, comandos, descripciones y etiquetas.
- Escribí un nombre y pulsá **Crear categoría**. Seleccioná un comando y una categoría personalizada en el selector junto a **Agregar / quitar** para cambiar su pertenencia. Un comando puede estar en varias categorías. Para guardar el orden de la vista, vaciá la búsqueda y arrastrá las tarjetas.
- **Vista previa** muestra el texto efectivo. Cambiá el directorio, elegí un parámetro y editá su valor. Al pulsar **Ejecutar**, la app recuerda los valores usados. **Guardar valores** también permite guardarlos sin ejecutar. Si el comando usa `project_root` como directorio, la carpeta guardada se comparte con las demás entradas de ese proyecto.
- **Copiar** copia el comando resuelto, o la plantilla si todavía faltan valores. **Ejecutar** abre una terminal visible. La terminal muestra el código de salida y queda abierta para leer la salida.
- **Historial** muestra hasta mil ejecuciones recientes en la ventana. `cmdh history --limit N` permite consultar más registros. Cada registro conserva el comando y el directorio efectivos.
- **Cerrar la ventana** deja la app en la bandeja. Usá el icono de la bandeja para abrirla o su menú **Salir** para cerrar el proceso.

El primer inicio carga 38 comandos de [COMANDOS_example.md](COMANDOS_example.md). Elegí la carpeta real de Lyric Voice Sync antes de ejecutarlos. Si tus agentes ya crearon entradas, `cmdh import-example` agrega el ejemplo de forma explícita sin reemplazar entradas existentes.

## Biblioteca personal

Para agregar una colección como Docker, abrí la Biblioteca personal y elegí **Nueva colección**. Una vez creada, aparece en el selector de colecciones, en **Nuevo comando** y en **Guardar en biblioteca**.

Abrí **Biblioteca personal** desde el menú de acciones. Las colecciones PostgreSQL, Linux y Windows están disponibles aunque todavía no tengan comandos. Desde el catálogo, usá **Guardar en biblioteca** y elegí una colección. La copia conserva la plantilla y los valores actuales, que luego podés editar desde la biblioteca.

También podés usar **Nuevo comando** dentro de la biblioteca. Escribí marcadores como `{{base}}` en el comando para crear campos editables.

## Integración con agentes

Al configurar un agente, la app registra el proyecto, guarda su carpeta y lo selecciona en el catálogo. El proyecto aparece en el filtro aunque todavía no tenga comandos.

Para quitar esa asociación, seleccioná el proyecto y elegí **Desasociar proyecto**. La app quita la carpeta guardada y su sección de `COMMAND_HELPER_AGENT.md`. El catálogo y el historial del proyecto siguen disponibles.

```powershell
cmdh capture --project 'Mi proyecto' --category 'Git y versiones' --command 'git status --short --branch'
cmdh capture --project 'Mi proyecto' --category Verificación --command-file .\verificacion.ps1
cmdh record --project 'Mi proyecto' --category Verificación --exit-code 1 --command 'cargo test'
cmdh list --project 'Mi proyecto'
cmdh history --project 'Mi proyecto' --limit 25
```

`capture` guarda el comando antes de ejecutarlo, transmite su salida a la terminal y devuelve su código de salida. Cada ejecución crea una fila de historial, incluso cuando se repite el comando. El catálogo reutiliza una entrada cuando coinciden proyecto, shell, directorio y comando, o cuando se indica `--id`. `record` sirve para comandos ejecutados en sesiones o herramientas separadas y acepta el código de salida si está disponible. La cobertura depende de que los agentes usen estos dos mecanismos. El programa no intercepta herramientas ajenas ni recupera comandos ejecutados antes de instalarlo.

Usá `--cwd` para indicar la carpeta efectiva y `--shell` para elegir `powershell`, `pwsh`, `cmd` o `bash`. El shell elegido debe estar instalado. PowerShell se inicia sin perfiles. `cmd` admite una línea. Los comandos dependen del entorno disponible cuando se ejecutan, incluidas las variables de entorno, los programas del PATH y el estado del proyecto.

## Plantillas editables

Creá un archivo JSON UTF-8 con esta estructura y cargalo con `cmdh put .\comando.json`. El `id` identifica la entrada y permite actualizarla. `cmdh show ID` devuelve el JSON para editarlo.

```json
{
  "id": "mi-proyecto:android:instalar",
  "project": "Mi proyecto",
  "category": "Android",
  "title": "Instalar el APK",
  "description": "Instala una compilación en el dispositivo seleccionado.",
  "shell": "powershell",
  "command": "adb -s {{serial}} install -r {{apk}}",
  "cwd": "{{project_root}}",
  "variables": {
    "project_root": { "label": "Carpeta del proyecto" },
    "serial": { "label": "Dispositivo", "default": "emulator-5554" },
    "apk": { "label": "Ruta del APK", "default": "./build/app.apk" }
  },
  "tags": ["adb", "release"]
}
```

- `{{nombre}}` y `{{nombre:literal}}` producen un argumento con las comillas del shell. Colocá el marcador fuera de comillas. En el directorio los valores se insertan tal como se escriben. Un parámetro sin `default` requiere un valor.
- Usá `choices` para limitar un parámetro a un conjunto de valores. `{{nombre:raw}}` inserta texto sin escapar para banderas, fragmentos o valores dentro de una expresión. Las plantillas de `cmd` requieren `:raw` en el comando.
- `capture` y `record` guardan texto literal con `"template": false`. Para transformarlo en plantilla, cambiá esa propiedad a `true` y agregá las variables correspondientes.
- `cmdh preview ID --var nombre=valor` devuelve el comando y el directorio resueltos. `cmdh run ID --var nombre=valor` ejecuta esa resolución. Podés repetir `--var` o usar `--cwd`. Los valores que se guardan desde la ventana se aplican a la ventana. La CLI usa las opciones explícitas y los valores predeterminados del catálogo.

La base se guarda en `%LOCALAPPDATA%\CommandHelper\catalog.sqlite3`. `cmdh data-path` muestra la ruta activa. `COMMAND_HELPER_DB` permite que ambos programas usen otra ruta absoluta. El registro guarda el texto de los comandos y sus códigos de salida. Dejá los valores de credenciales en el entorno del shell.
