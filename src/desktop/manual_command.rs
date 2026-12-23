use super::*;
use command_helper::template::{Shell, command_parameters};

const PROJECT_FIELD: usize = 201;
const CATEGORY_FIELD: usize = 202;
const TITLE_FIELD: usize = 203;
const SHELL_FIELD: usize = 204;
const DIRECTORY_FIELD: usize = 205;
const CHOOSE_DIRECTORY: usize = 206;
const COMMAND_FIELD: usize = 207;
const SAVE_COMMAND: usize = IDOK as usize;
const CANCEL_COMMAND: usize = IDCANCEL as usize;
const SHELLS: [Shell; 4] = [Shell::Powershell, Shell::Pwsh, Shell::Cmd, Shell::Bash];

pub(super) struct Draft {
    library: bool,
    dpi: i32,
    projects: Vec<String>,
    categories: Vec<String>,
    roots: BTreeMap<String, String>,
    project: String,
    category: String,
    suggested_directory: String,
    original: Option<Entry>,
}

impl Draft {
    pub(super) fn new(app: &App) -> Self {
        unsafe {
            let project = index(app.controls.project, CB_GETCURSEL)
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| app.projects.get(index))
                .cloned()
                .unwrap_or_default();
            let category = index(app.controls.category, CB_GETCURSEL)
                .and_then(|index| index.checked_sub(1))
                .filter(|&index| index < app.native_category_count)
                .and_then(|index| app.categories.get(index))
                .cloned()
                .unwrap_or_else(|| "General".into());
            let mut draft = Self {
                library: app.in_library,
                original: None,
                dpi: app.dpi,
                projects: app.projects.clone(),
                categories: unique(app.entries.iter().map(|entry| entry.category.as_str())),
                suggested_directory: default_directory(&app.project_roots, &project),
                roots: app.project_roots.clone(),
                project,
                category,
            };
            if draft.library {
                draft.projects = vec![LIBRARY_PROJECT.into()];
                draft.project = LIBRARY_PROJECT.into();
                draft.suggested_directory = default_directory(&draft.roots, LIBRARY_PROJECT);
                draft.categories.clone_from(&app.library_collections);
                if !draft.categories.contains(&draft.category) {
                    draft.category = draft.categories[0].clone();
                }
            }
            draft
        }
    }

    pub(super) fn edit(&mut self, entry: Entry) {
        self.project.clone_from(&entry.project);
        self.category.clone_from(&entry.category);
        self.suggested_directory.clone_from(&entry.cwd);
        self.original = Some(entry);
    }
}

fn default_directory(roots: &BTreeMap<String, String>, project: &str) -> String {
    roots
        .get(project)
        .filter(|path| project != LIBRARY_PROJECT && Path::new(path).is_dir())
        .cloned()
        .or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .filter(|path| Path::new(path).is_absolute() && Path::new(path).is_dir())
        })
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .and_then(|path| path.into_os_string().into_string().ok())
        })
        .unwrap_or_else(|| "C:\\".into())
}

struct Dialog {
    draft: Draft,
    fonts: Fonts,
    store: Store,
    saved: Option<Entry>,
}

pub(super) unsafe fn show(parent: HWND, draft: Draft) -> Result<Option<Entry>> {
    let mut dialog = Dialog {
        fonts: Fonts::new(draft.dpi),
        draft,
        store: Store::open()?,
        saved: None,
    };
    // DLGTEMPLATE followed by empty menu, default dialog class and empty title.
    #[repr(C, align(4))]
    struct Template([u16; 12]);
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32 | DS_CENTER as u32;
    let template = Template([
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        330,
        254,
        0,
        0,
        0,
    ]);
    let result = DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        template.0.as_ptr().cast(),
        parent,
        Some(dialog_proc),
        &mut dialog as *mut Dialog as LPARAM,
    );
    check(result != -1, "No se pudo abrir el formulario")?;
    Ok(dialog.saved)
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        let dialog = &*(lp as *const Dialog);
        dialog.initialize(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        return 1;
    }
    let dialog = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
    match msg {
        WM_ERASEBKGND => {
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            fill(wp as HDC, area, BG);
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = wp as HDC;
            let background = if msg == WM_CTLCOLORSTATIC { BG } else { INPUT };
            SetTextColor(dc, TEXT);
            SetBkColor(dc, background);
            SetDCBrushColor(dc, background);
            GetStockObject(DC_BRUSH) as isize
        }
        WM_COMMAND if !dialog.is_null() => {
            match (wp & 0xffff, (wp >> 16) as u32) {
                (PROJECT_FIELD, CBN_SELCHANGE | CBN_EDITCHANGE) => {
                    let project = GetDlgItem(hwnd, PROJECT_FIELD as i32);
                    let project = if (wp >> 16) as u32 == CBN_SELCHANGE {
                        combo_text(project)
                    } else {
                        get_text(project)
                    };
                    (*dialog).suggest_directory(hwnd, project.trim());
                }
                (CHOOSE_DIRECTORY, BN_CLICKED) => match App::pick_project_folder(hwnd) {
                    Ok(Some(folder)) => set_text(
                        GetDlgItem(hwnd, DIRECTORY_FIELD as i32),
                        &folder.to_string_lossy(),
                    ),
                    Ok(None) => {}
                    Err(error) => show_error(hwnd, &error),
                },
                (SAVE_COMMAND, BN_CLICKED) => match (*dialog).save(hwnd) {
                    Ok(entry) => {
                        (*dialog).saved = Some(entry);
                        EndDialog(hwnd, IDOK as isize);
                    }
                    Err(error) => show_error(hwnd, &error),
                },
                (CANCEL_COMMAND, BN_CLICKED) => {
                    EndDialog(hwnd, IDCANCEL as isize);
                }
                _ => return 0,
            }
            1
        }
        _ => 0,
    }
}

impl Dialog {
    unsafe fn initialize(&self, hwnd: HWND) {
        let original = self.draft.original.as_ref();
        set_text(
            hwnd,
            if original.is_some() {
                "Editar comando"
            } else {
                "Nuevo comando"
            },
        );
        let dpi = self.draft.dpi;
        let mut bounds = rect(dpi, 0, 0, 620, 518);
        AdjustWindowRectEx(
            &mut bounds,
            GetWindowLongPtrW(hwnd, GWL_STYLE) as u32,
            0,
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
        );
        let mut owner = RECT::default();
        GetWindowRect(GetWindow(hwnd, GW_OWNER), &mut owner);
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        SetWindowPos(
            hwnd,
            null_mut(),
            (owner.left + owner.right - width) / 2,
            (owner.top + owner.bottom - height) / 2,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );

        let control = |id, class, text, style, font, x, y, width, height| {
            let handle = child(hwnd, id, class, text, style, font);
            let area = rect(dpi, x, y, width, height);
            MoveWindow(
                handle,
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                0,
            );
            handle
        };
        let label = |text, x, y, width| {
            control(0, w!("STATIC"), text, 0, self.fonts.small, x, y, width, 20);
        };
        let combo = |id, x, y, width, style| {
            control(
                id,
                w!("COMBOBOX"),
                "",
                WS_TABSTOP | WS_VSCROLL | style,
                self.fonts.body,
                x,
                y,
                width,
                185,
            )
        };
        let edit = |id, text, x, y, width| {
            control(
                id,
                w!("EDIT"),
                text,
                WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                self.fonts.body,
                x,
                y,
                width,
                27,
            )
        };
        label("Proyecto", 24, 19, 275);
        let project = combo(PROJECT_FIELD, 24, 40, 277, CBS_DROPDOWN as u32);
        fill_combo(
            project,
            None,
            &self.draft.projects,
            Some(&self.draft.project),
        );
        set_text(project, &self.draft.project);
        if self.draft.library || original.is_some() {
            EnableWindow(project, 0);
        }
        label("Categoría", 319, 19, 277);
        let style = if self.draft.library {
            CBS_DROPDOWNLIST
        } else {
            CBS_DROPDOWN
        };
        let category = combo(CATEGORY_FIELD, 319, 40, 277, style as u32);
        fill_combo(
            category,
            None,
            &self.draft.categories,
            Some(&self.draft.category),
        );
        if !self.draft.library {
            set_text(category, &self.draft.category);
        }
        label("Título (opcional)", 24, 79, 399);
        edit(
            TITLE_FIELD,
            original.map_or("", |entry| entry.title.as_str()),
            24,
            100,
            390,
        );
        label("Shell", 432, 79, 164);
        let shell = combo(SHELL_FIELD, 432, 100, 164, CBS_DROPDOWNLIST as u32);
        fill_combo(
            shell,
            None,
            &SHELLS.map(|shell| shell.executable().to_owned()),
            original.map(|entry| entry.shell.executable()),
        );
        label("Directorio de trabajo (opcional)", 24, 139, 572);
        let directory = edit(
            DIRECTORY_FIELD,
            &self.draft.suggested_directory,
            24,
            160,
            432,
        );
        let choose_directory = control(
            CHOOSE_DIRECTORY,
            w!("BUTTON"),
            "Elegir carpeta",
            WS_TABSTOP,
            self.fonts.body,
            468,
            160,
            128,
            27,
        );
        if original.is_some() {
            EnableWindow(directory, 0);
            EnableWindow(choose_directory, 0);
        }
        label(
            if self.draft.library || original.is_some_and(|entry| entry.template) {
                "Comando · Usá {{nombre}} para un parámetro"
            } else {
                "Comando"
            },
            24,
            199,
            572,
        );
        let command_text = original.map_or_else(String::new, |entry| {
            entry.command.replace("\r\n", "\n").replace('\n', "\r\n")
        });
        control(
            COMMAND_FIELD,
            w!("EDIT"),
            &command_text,
            WS_BORDER
                | WS_TABSTOP
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_AUTOVSCROLL as u32
                | ES_WANTRETURN as u32,
            self.fonts.code,
            24,
            220,
            572,
            230,
        );
        control(
            CANCEL_COMMAND,
            w!("BUTTON"),
            "Cancelar",
            WS_TABSTOP,
            self.fonts.body,
            356,
            468,
            108,
            32,
        );
        control(
            SAVE_COMMAND,
            w!("BUTTON"),
            "Guardar",
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            self.fonts.bold,
            476,
            468,
            120,
            32,
        );
        SendMessageW(hwnd, DM_SETDEFID, SAVE_COMMAND, 0);
    }

    unsafe fn suggest_directory(&mut self, hwnd: HWND, project: &str) {
        let control = GetDlgItem(hwnd, DIRECTORY_FIELD as i32);
        let current = get_text(control);
        if current.is_empty() || current == self.draft.suggested_directory {
            self.draft.suggested_directory = default_directory(&self.draft.roots, project);
            set_text(control, &self.draft.suggested_directory);
        }
    }

    unsafe fn save(&self, hwnd: HWND) -> Result<Entry> {
        let text = |id| get_text(GetDlgItem(hwnd, id));
        let command = text(COMMAND_FIELD as i32).replace("\r\n", "\n");
        let title = text(TITLE_FIELD as i32);
        let category = if self.draft.library {
            combo_text(GetDlgItem(hwnd, CATEGORY_FIELD as i32))
        } else {
            text(CATEGORY_FIELD as i32).trim().into()
        };
        if self.draft.library {
            ensure!(
                self.draft.categories.contains(&category),
                "Elegí una colección de la biblioteca"
            );
        }
        if let Some(original) = &self.draft.original {
            let mut entry = original.clone();
            entry.command = command;
            entry.category = category;
            if !title.trim().is_empty() {
                entry.title = title.trim().to_owned();
            }
            entry.shell = index(GetDlgItem(hwnd, SHELL_FIELD as i32), CB_GETCURSEL)
                .and_then(|index| SHELLS.get(index).copied())
                .unwrap_or(original.shell);
            if original.template || self.draft.library {
                let mut variables = command_parameters(&entry.command);
                if original.template {
                    variables.extend(command_parameters(&entry.cwd));
                }
                for (name, variable) in &mut variables {
                    if let Some(previous) = original.variables.get(name) {
                        *variable = previous.clone();
                    }
                }
                entry.template = !variables.is_empty();
                entry.variables = variables;
            }
            self.store.put(&entry)?;
            return Ok(entry);
        }
        let variables = if self.draft.library {
            command_parameters(&command)
        } else {
            BTreeMap::new()
        };
        let project = text(PROJECT_FIELD as i32).trim().to_owned();
        let cwd = text(DIRECTORY_FIELD as i32).trim().to_owned();
        let cwd = if cwd.is_empty() {
            default_directory(&self.draft.roots, &project)
        } else {
            cwd
        };
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            project,
            category,
            title: if title.trim().is_empty() {
                command
                    .lines()
                    .map(str::trim)
                    .find(|line| !line.is_empty())
                    .unwrap_or("Comando")
                    .chars()
                    .take(120)
                    .collect()
            } else {
                title.trim().into()
            },
            description: String::new(),
            shell: index(GetDlgItem(hwnd, SHELL_FIELD as i32), CB_GETCURSEL)
                .and_then(|index| SHELLS.get(index).copied())
                .unwrap_or_default(),
            command,
            cwd,
            template: !variables.is_empty(),
            variables,
            tags: Vec::new(),
        };
        entry.validate()?;
        if !self.draft.library {
            ensure!(
                entry.project != LIBRARY_PROJECT,
                "Creá este comando desde la Biblioteca personal"
            );
        }
        ensure!(
            Path::new(&entry.cwd).is_absolute(),
            "Ingresá una ruta absoluta para el directorio de trabajo"
        );
        self.store.put(&entry)?;
        Ok(entry)
    }
}

unsafe fn show_error(hwnd: HWND, error: &anyhow::Error) {
    MessageBoxW(
        hwnd,
        wide(&format!("{error:#}")).as_ptr(),
        w!("Nuevo comando"),
        MB_OK | MB_ICONWARNING,
    );
}
