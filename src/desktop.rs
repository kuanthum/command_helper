#![allow(unsafe_op_in_unsafe_fn)]

mod manual_command;

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    mem::{size_of, size_of_val},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
    ptr::{null, null_mut},
};

use anyhow::{Context, Result, ensure};
use command_helper::{
    execution::ConsoleMode,
    import_example,
    store::{LIBRARY_PROJECT, Preset, Run, Store, data_path},
    template::{Entry, Resolved},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
    UI::{
        Controls::{
            DL_BEGINDRAG, DL_CANCELDRAG, DL_DRAGGING, DL_DROPPED, DL_MOVECURSOR, DRAGLISTINFO,
            DRAGLISTMSGSTRING, DRAWITEMSTRUCT, DrawInsert, EM_SETCUEBANNER, EM_SETMARGINS,
            EM_SETREADONLY, EM_SETSEL, LBItemFromPt, MEASUREITEMSTRUCT, MakeDragList, ODS_FOCUS,
            ODS_SELECTED, SetWindowTheme,
        },
        HiDpi::GetDpiForSystem,
        Input::KeyboardAndMouse::{
            EnableWindow, GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_DOWN, VK_RETURN,
        },
        Shell::*,
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::{BOOL, PCWSTR, w};

const TRAY: u32 = WM_APP + 1;
const TICK: usize = 1;
const ALL_PROJECTS: &str = "Todos los proyectos";
const ALL_CATEGORIES: &str = "Todas las categorías";
const CLASS: PCWSTR = w!("CommandHelper.Desktop");

const BG: COLORREF = rgb(15, 20, 31);
const PANEL: COLORREF = rgb(23, 31, 46);
const INPUT: COLORREF = rgb(12, 18, 30);
const BORDER: COLORREF = rgb(43, 57, 79);
const TEXT: COLORREF = rgb(237, 243, 254);
const MUTED: COLORREF = rgb(164, 181, 207);
const ACCENT: COLORREF = rgb(105, 232, 197);
const ICON_BACKGROUND: COLORREF = rgb(30, 63, 69);
const INK: COLORREF = rgb(11, 35, 39);
const ERROR: COLORREF = rgb(255, 173, 166);
const CONSOLE_MODES: [(ConsoleMode, &str, &str); 5] = [
    (ConsoleMode::Interactive, "Seguir en consola", "interactive"),
    (ConsoleMode::Close, "Cerrar al terminar", "close"),
    (ConsoleMode::Pause, "Esperar Enter", "pause"),
    (ConsoleMode::Reuse, "Reutilizar consola", "reuse"),
    (ConsoleMode::Warp, "Abrir en Warp", "close"),
];
const CARD_PALETTE: [(&str, PCWSTR, COLORREF); 12] = [
    ("blue", w!("Azul"), rgb(117, 174, 255)),
    ("green", w!("Verde"), rgb(139, 209, 146)),
    ("orange", w!("Naranja"), rgb(248, 165, 102)),
    ("violet", w!("Violeta"), rgb(186, 156, 255)),
    ("pink", w!("Rosa"), rgb(245, 151, 205)),
    ("yellow", w!("Amarillo"), rgb(234, 207, 103)),
    ("teal", w!("Turquesa"), rgb(105, 232, 197)),
    ("red", w!("Rojo"), rgb(252, 125, 126)),
    ("cyan", w!("Celeste"), rgb(102, 209, 241)),
    ("lime", w!("Lima"), rgb(193, 221, 113)),
    ("peach", w!("Durazno"), rgb(255, 186, 163)),
    ("gray", w!("Gris"), rgb(169, 185, 208)),
];

const PROJECT: usize = 100;
const CATEGORY: usize = 101;
const SEARCH: usize = 102;
const LIST: usize = 103;
const CWD: usize = 104;
const PREVIEW: usize = 108;
const CATALOG: usize = 109;
const HISTORY: usize = 110;
const COPY: usize = 111;
const RUN: usize = 112;
const SAVE: usize = 113;
const SETUP: usize = 114;
const UNLINK: usize = 115;
const NEW_CATEGORY: usize = 116;
const CATEGORY_NAME: usize = 117;
const MEMBERSHIP_CATEGORY: usize = 118;
const MEMBERSHIP: usize = 119;
const AGENT_FILE: &str = "COMMAND_HELPER_AGENT.md";
const AGENT_START: &str = "<!-- command-helper:start -->";
const AGENT_END: &str = "<!-- command-helper:end -->";
const TRAY_OPEN: usize = 120;
const TRAY_EXIT: usize = 121;
const DESCRIPTION: usize = 122;
const CONSOLE_MODE: usize = 123;
const MANAGE_CATEGORIES: usize = 124;
const EDIT_DIRECTORY: usize = 126;
const ACTIONS_MENU: usize = 127;
const CARD_COLOR_MENU: usize = 128;
const DEFAULT_CARD_COLOR: usize = 129;
const CARD_COLOR_BASE: usize = 130;
const NEW_COMMAND: usize = 142;
const LIBRARY: usize = 143;
const SAVE_LIBRARY: usize = 144;
const EDIT_COMMAND: usize = 145;
const NEXT_PARAMETERS: usize = 125;
const PARAMETER_BASE: usize = 1000;
const PARAMETERS_PER_PAGE: usize = 4;

#[derive(Default)]
struct Controls {
    description: HWND,
    project: HWND,
    category: HWND,
    search: HWND,
    list: HWND,
    cwd: HWND,
    edit_directory: HWND,
    preview: HWND,
    manage_categories: HWND,
    next_parameters: HWND,
    actions_menu: HWND,
    card_color: HWND,
    new_command: HWND,
    edit_command: HWND,
    save_library: HWND,
    copy: HWND,
    run: HWND,
    console_mode: HWND,
    save: HWND,
    category_name: HWND,
    new_category: HWND,
    membership_category: HWND,
    membership: HWND,
}

struct Fonts {
    body: HFONT,
    bold: HFONT,
    small: HFONT,
    hero: HFONT,
    title: HFONT,
    code: HFONT,
}

struct ParameterField {
    name: String,
    label: String,
    choices: bool,
    control: HWND,
}

struct App {
    hwnd: HWND,
    dpi: i32,
    controls: Controls,
    fonts: Fonts,
    icon: HICON,
    tray_ready: bool,
    restart_message: u32,
    store: Store,
    reusable_console: Option<(i64, Child)>,
    revision: i64,
    entries: Vec<Entry>,
    runs: Vec<Run>,
    rows: Vec<usize>,
    projects: Vec<String>,
    project_roots: BTreeMap<String, String>,
    categories: Vec<String>,
    custom_categories: BTreeMap<String, Vec<String>>,
    library_collections: Vec<String>,
    category_colors: BTreeMap<String, usize>,
    card_colors: BTreeMap<String, String>,
    native_category_count: usize,
    drag_message: u32,
    drag_source: Option<usize>,
    description_target: Option<(String, String, bool)>,
    in_history: bool,
    in_library: bool,
    selected: Option<usize>,
    parameter_fields: Vec<ParameterField>,
    parameter_page: usize,
    managing_categories: bool,
    editing_directory: bool,
    preset: Preset,
    resolved: Option<Resolved>,
    status: (String, bool),
}

pub fn run() {
    unsafe {
        SetProcessDPIAware();
        if let Err(error) = start() {
            MessageBoxW(
                null_mut(),
                wide(&format!("{error:#}")).as_ptr(),
                w!("Command Helper"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

unsafe fn start() -> Result<()> {
    let mut store = Store::open()?;
    if store.entries()?.is_empty() {
        import_example(&mut store)?;
    }
    let instance = GetModuleHandleW(null());
    let icon = make_icon();
    let class = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: CLASS,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hIcon: icon,
        ..Default::default()
    };
    check(
        RegisterClassW(&class) != 0,
        "No se pudo registrar la ventana",
    )?;
    let dpi = GetDpiForSystem().max(96) as i32;
    let mut work_area = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work_area as *mut RECT).cast(), 0);
    let available_width = work_area.right - work_area.left;
    let available_height = work_area.bottom - work_area.top;
    let width = scale(dpi, 1170).min(available_width.max(scale(dpi, 920)));
    let height = scale(dpi, 800).min(available_height.max(scale(dpi, 720)));
    let left = work_area.left + (available_width - width).max(0) / 2;
    let top = work_area.top + (available_height - height).max(0) / 2;
    let app = RefCell::new(App {
        hwnd: null_mut(),
        dpi,
        controls: Controls::default(),
        fonts: Fonts::new(dpi),
        icon,
        tray_ready: false,
        restart_message: RegisterWindowMessageW(w!("TaskbarCreated")),
        store,
        reusable_console: None,
        revision: -1,
        entries: Vec::new(),
        runs: Vec::new(),
        rows: Vec::new(),
        projects: Vec::new(),
        project_roots: BTreeMap::new(),
        categories: Vec::new(),
        custom_categories: BTreeMap::new(),
        library_collections: Vec::new(),
        category_colors: BTreeMap::new(),
        card_colors: BTreeMap::new(),
        native_category_count: 0,
        drag_message: RegisterWindowMessageW(DRAGLISTMSGSTRING),
        drag_source: None,
        description_target: None,
        in_history: false,
        in_library: false,
        selected: None,
        parameter_fields: Vec::new(),
        parameter_page: 0,
        managing_categories: false,
        editing_directory: false,
        preset: Preset::default(),
        resolved: None,
        status: (String::new(), false),
    });
    let hwnd = CreateWindowExW(
        0,
        CLASS,
        w!("Command Helper"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        left,
        top,
        width,
        height,
        null_mut(),
        null_mut(),
        instance,
        (&app as *const RefCell<App>).cast(),
    );
    check(!hwnd.is_null(), "No se pudo crear la ventana")?;
    let dark: BOOL = 1;
    DwmSetWindowAttribute(
        hwnd,
        20,
        (&dark as *const BOOL).cast(),
        size_of::<BOOL>() as u32,
    );
    DwmSetWindowAttribute(
        hwnd,
        35,
        (&BG as *const COLORREF).cast(),
        size_of::<COLORREF>() as u32,
    );
    {
        let mut state = app.borrow_mut();
        if let Err(error) = state.reload(false) {
            state.report(format!("{error:#}"), true);
        }
        state.layout();
        state.tray_ready = state.tray(NIM_ADD);
    }
    SetTimer(hwnd, TICK, 900, None);
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    let mut message = MSG::default();
    loop {
        let result = GetMessageW(&mut message, null_mut(), 0, 0);
        if result <= 0 {
            check(result == 0, "Falló el bucle de la ventana")?;
            break;
        }
        if message.message == WM_KEYDOWN {
            let state = app.borrow();
            let search = state.controls.search;
            let list = state.controls.list;
            let has_results = !state.rows.is_empty();
            let description = state.controls.description;
            let category_name = state.controls.category_name;
            drop(state);
            if message.wParam == b'F' as usize && GetKeyState(VK_CONTROL as i32) < 0 {
                SetFocus(search);
                SendMessageW(search, EM_SETSEL, 0, -1);
                continue;
            }
            if message.wParam == VK_DOWN as usize && message.hwnd == search && has_results {
                SetFocus(list);
                continue;
            }
            if message.wParam == VK_RETURN as usize && message.hwnd == description {
                let mut state = app.borrow_mut();
                match state.save_description() {
                    Ok(()) => state.report("Descripción guardada", false),
                    Err(error) => state.report(format!("{error:#}"), true),
                }
                continue;
            }
            if message.wParam == VK_RETURN as usize && message.hwnd == category_name {
                app.borrow_mut().handle_command(NEW_CATEGORY, BN_CLICKED);
                continue;
            }
        }
        if !(WM_KEYFIRST..=WM_KEYLAST).contains(&message.message)
            || IsDialogMessageW(hwnd, &message) == 0
        {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    UnregisterClassW(CLASS, instance);
    Ok(())
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // EDIT can request its colors synchronously during text or layout updates.
    if matches!(
        msg,
        WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC
    ) {
        let dc = wp as HDC;
        SetTextColor(dc, TEXT);
        SetBkColor(dc, INPUT);
        SetDCBrushColor(dc, INPUT);
        return GetStockObject(DC_BRUSH) as LRESULT;
    }
    if msg == WM_NCCREATE {
        let create = &*(lp as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
    let Some(state) = state.as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    if msg == WM_COMMAND && matches!(wp, NEW_COMMAND | EDIT_COMMAND) {
        let editing = wp == EDIT_COMMAND;
        let draft = state.try_borrow().ok().and_then(|app| {
            let mut draft = manual_command::Draft::new(&app);
            if editing {
                draft.edit(app.entry()?.clone());
            }
            Some(draft)
        });
        if let Some(draft) = draft {
            let result = manual_command::show(hwnd, draft);
            if let Ok(mut app) = state.try_borrow_mut() {
                match result {
                    Ok(Some(entry)) => {
                        let same_category = app
                            .entry()
                            .is_some_and(|old| old.category == entry.category);
                        let refresh = if editing && same_category {
                            app.reload(true)
                        } else {
                            app.show_manual_entry(&entry)
                        };
                        if let Err(error) = refresh {
                            app.report(format!("Comando guardado. {error:#}"), true);
                        } else {
                            app.report("Comando guardado", false);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => app.report(format!("{error:#}"), true),
                }
            }
        }
        return 0;
    }
    if msg == WM_COMMAND && wp == ACTIONS_MENU {
        if let Ok(app) = state.try_borrow() {
            let anchor = app.controls.actions_menu;
            let in_history = app.in_history;
            let in_library = app.in_library;
            drop(app);
            show_actions_menu(hwnd, anchor, in_history, in_library);
        }
        return 0;
    }
    if msg == WM_COMMAND && wp == SAVE_LIBRARY {
        let options = state
            .try_borrow()
            .ok()
            .map(|app| (app.controls.save_library, app.library_collections.clone()));
        if let Some((anchor, collections)) = options {
            let menu = CreatePopupMenu();
            if !menu.is_null() {
                for (index, collection) in collections.iter().enumerate() {
                    AppendMenuW(menu, MF_STRING, index + 1, wide(collection).as_ptr());
                }
                let command = track_anchored_menu(hwnd, anchor, menu);
                if let Some(category) = command
                    .checked_sub(1)
                    .and_then(|index| collections.get(index))
                    && let Ok(mut app) = state.try_borrow_mut()
                {
                    match app.save_to_library(category) {
                        Ok(()) => app.report(
                            format!("Guardado en Biblioteca personal / {category}"),
                            false,
                        ),
                        Err(error) => app.report(format!("{error:#}"), true),
                    }
                }
            }
        }
        return 0;
    }
    if msg == WM_COMMAND && wp == CARD_COLOR_MENU {
        if let Ok(app) = state.try_borrow()
            && let Some(entry) = app.entry()
        {
            let id = entry.id.clone();
            let anchor = app.controls.card_color;
            let selected = app
                .card_colors
                .get(&id)
                .and_then(|color| CARD_PALETTE.iter().position(|item| item.0 == color))
                .map_or(DEFAULT_CARD_COLOR, |index| CARD_COLOR_BASE + index);
            drop(app);
            if let Some(color) = show_card_color_menu(hwnd, anchor, selected)
                && let Ok(mut app) = state.try_borrow_mut()
            {
                match app.store.save_card_color(&id, color) {
                    Ok(()) => {
                        if let Some(color) = color {
                            app.card_colors.insert(id, color.into());
                        } else {
                            app.card_colors.remove(&id);
                        }
                        invalidate(hwnd);
                    }
                    Err(error) => app.report(format!("{error:#}"), true),
                }
            }
        }
        return 0;
    }
    if msg == WM_COMMAND && wp == SETUP {
        // The picker runs a modal message loop and the parent must remain paintable.
        let folder = App::pick_project_folder(hwnd);
        if let Ok(mut app) = state.try_borrow_mut() {
            match folder.and_then(|folder| folder.map(|root| app.configure_agent(root)).transpose())
            {
                Ok(Some(path)) => app.report(
                    format!(
                        "Proyecto configurado · Indicá al agente que lea {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    false,
                ),
                Ok(None) => {}
                Err(error) => app.report(format!("{error:#}"), true),
            }
        }
        invalidate(hwnd);
        return 0;
    }
    let Ok(mut app) = state.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        message if message == app.drag_message && message != 0 => {
            return app.drag_card(&*(lp as *const DRAGLISTINFO));
        }
        WM_CREATE => {
            app.hwnd = hwnd;
            app.controls = Controls::new(hwnd, &app.fonts);
            SendMessageW(
                app.controls.list,
                LB_SETITEMHEIGHT,
                0,
                scale(app.dpi, 54) as LPARAM,
            );
        }
        WM_SIZE => {
            if wp != SIZE_MINIMIZED as usize {
                app.layout();
            }
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lp as *mut MINMAXINFO);
            info.ptMinTrackSize.x = scale(app.dpi, 920);
            info.ptMinTrackSize.y = scale(app.dpi, 720);
        }
        WM_COMMAND => app.handle_command(wp & 0xffff, (wp >> 16) as u32),
        WM_TIMER if wp == TICK => {
            if app.drag_source.is_none()
                && IsWindowVisible(hwnd) != 0
                && app
                    .store
                    .change_version()
                    .is_ok_and(|version| version != app.revision)
                && let Err(error) = app.reload(true)
            {
                app.report(format!("{error:#}"), true);
            }
        }
        WM_MEASUREITEM => {
            let item = &mut *(lp as *mut MEASUREITEMSTRUCT);
            if item.CtlID as usize == LIST {
                item.itemHeight = scale(app.dpi, 54) as u32;
                return 1;
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_DRAWITEM => {
            app.draw_item(&*(lp as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => app.paint(),
        WM_CLOSE => {
            if app.tray_ready {
                ShowWindow(hwnd, SW_HIDE);
            } else {
                PostMessageW(hwnd, WM_COMMAND, TRAY_EXIT, 0);
            }
        }
        TRAY => match lp as u32 {
            WM_LBUTTONUP => app.open(),
            WM_RBUTTONUP | WM_CONTEXTMENU => app.tray_menu(),
            _ => {}
        },
        WM_DESTROY => {
            KillTimer(hwnd, TICK);
            app.tray(NIM_DELETE);
            PostQuitMessage(0);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        value if value != 0 && value == app.restart_message => {
            app.tray_ready = app.tray(NIM_ADD);
            if !app.tray_ready && IsWindowVisible(hwnd) == 0 {
                app.open();
            }
        }
        _ => {
            // Default handling of WM_WINDOWPOSCHANGED sends WM_SIZE synchronously.
            drop(app);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
    }
    0
}

impl App {
    fn save_to_library(&mut self, category: &str) -> Result<()> {
        let mut entry = self.entry().cloned().context("Seleccioná un comando")?;
        entry.id = format!("library:{category}:{}", entry.id);
        entry.project = LIBRARY_PROJECT.to_owned();
        entry.category = category.to_owned();
        self.store.add_library_entry(&entry, &self.preset)
    }

    unsafe fn show_manual_entry(&mut self, entry: &Entry) -> Result<()> {
        self.in_history = false;
        self.in_library = entry.project == LIBRARY_PROJECT;
        set_text(self.controls.search, "");
        self.reload(false)?;
        if !self.in_library {
            fill_combo(
                self.controls.project,
                Some(ALL_PROJECTS),
                &self.projects,
                Some(&entry.project),
            );
        }
        self.fill_categories(Some(&entry.category));
        self.refresh_rows(Some(&entry.id), false);
        Ok(())
    }

    unsafe fn handle_command(&mut self, id: usize, event: u32) {
        match (id, event) {
            (SEARCH, EN_SETFOCUS | EN_KILLFOCUS) => invalidate(self.hwnd),
            (PROJECT, CBN_SELCHANGE) => {
                self.fill_categories(None);
                self.refresh_rows(None, false);
            }
            (CONSOLE_MODE, CBN_SELCHANGE) => {
                self.preset.console_mode = index(self.controls.console_mode, CB_GETCURSEL)
                    .and_then(|index| CONSOLE_MODES.get(index))
                    .map(|&(mode, _, _)| mode);
            }
            (CATEGORY, CBN_SELCHANGE) | (SEARCH, EN_CHANGE) => {
                if id == CATEGORY
                    && let Some(custom) = index(self.controls.category, CB_GETCURSEL)
                        .and_then(|index| index.checked_sub(self.native_category_count + 1))
                {
                    SendMessageW(self.controls.membership_category, CB_SETCURSEL, custom, 0);
                }
                let key = self.selected_key();
                self.refresh_rows(key.as_deref(), true);
            }
            (LIST, LBN_SELCHANGE) => {
                let key = self.selected_key();
                self.selected = index(self.controls.list, LB_GETCURSEL)
                    .and_then(|row| self.rows.get(row))
                    .copied();
                if self.selected_key() != key {
                    self.load_detail(false);
                }
            }
            (CWD, EN_CHANGE) => {
                let value = get_text(self.controls.cwd);
                if self.entry().is_some_and(shared_root) {
                    if value.is_empty() {
                        self.preset.values.remove("project_root");
                    } else {
                        self.preset.values.insert("project_root".into(), value);
                    }
                    self.preset.cwd = None;
                } else {
                    self.preset.cwd = self
                        .entry()
                        .filter(|entry| value != entry.cwd)
                        .map(|_| value);
                }
                self.refresh_preview();
                self.layout();
            }
            (MANAGE_CATEGORIES, BN_CLICKED) => {
                self.managing_categories = !self.managing_categories;
                self.layout();
                if self.managing_categories {
                    SetFocus(self.controls.category_name);
                }
            }
            (EDIT_DIRECTORY, BN_CLICKED) => {
                self.editing_directory = !self.editing_directory;
                self.layout();
                if self.editing_directory {
                    SetFocus(self.controls.cwd);
                }
            }
            (NEXT_PARAMETERS, BN_CLICKED) => {
                let pages = self
                    .parameter_fields
                    .len()
                    .div_ceil(PARAMETERS_PER_PAGE)
                    .max(1);
                self.parameter_page = (self.parameter_page + 1) % pages;
                self.layout();
            }
            (id, EN_CHANGE | CBN_SELCHANGE) if id >= PARAMETER_BASE => {
                if let Some(field) = self.parameter_fields.get(id - PARAMETER_BASE) {
                    let value = if field.choices {
                        if index(field.control, CB_GETCURSEL) == Some(0) {
                            String::new()
                        } else {
                            combo_text(field.control)
                        }
                    } else {
                        get_text(field.control)
                    };
                    self.update_value(field.name.clone(), value);
                }
            }
            (CATALOG | HISTORY | LIBRARY, BN_CLICKED) => {
                let in_history = id == HISTORY;
                let in_library = id == LIBRARY;
                if self.in_history != in_history || self.in_library != in_library {
                    self.in_history = in_history;
                    self.in_library = in_library;
                    self.managing_categories = false;
                    if let Err(error) = self.reload(false) {
                        self.report(format!("{error:#}"), true);
                    }
                }
            }
            (COPY, BN_CLICKED) => {
                let command = self
                    .resolved
                    .as_ref()
                    .map(|resolved| resolved.command.as_str())
                    .or_else(|| self.entry().map(|entry| entry.command.as_str()));
                if let Some(command) = command {
                    let result = copy(self.hwnd, command);
                    match result {
                        Ok(()) => self.report(
                            if self.resolved.is_some() {
                                "Comando copiado"
                            } else {
                                "Plantilla copiada"
                            },
                            false,
                        ),
                        Err(error) => self.report(format!("{error:#}"), true),
                    }
                }
            }
            (RUN, BN_CLICKED) => {
                if let Err(error) = self.launch() {
                    self.report(format!("{error:#}"), true);
                }
            }
            (SAVE, BN_CLICKED) => {
                let result = self
                    .entry()
                    .cloned()
                    .context("Seleccioná un comando")
                    .and_then(|entry| self.store.save_preset(&entry, &self.preset));
                match result {
                    Ok(()) => self.report("Valores guardados", false),
                    Err(error) => self.report(format!("{error:#}"), true),
                }
            }
            (UNLINK, BN_CLICKED) => match self.unlink_project() {
                Ok(()) => self.report(
                    "Proyecto desasociado. El historial sigue disponible.",
                    false,
                ),
                Err(error) => self.report(format!("{error:#}"), true),
            },
            (NEW_CATEGORY | MEMBERSHIP, BN_CLICKED) => {
                if let Err(error) = self.edit_custom_category(id == NEW_CATEGORY) {
                    self.report(format!("{error:#}"), true);
                }
            }
            (TRAY_OPEN, _) => self.open(),
            (TRAY_EXIT, _) => {
                KillTimer(self.hwnd, TICK);
                self.tray(NIM_DELETE);
                DestroyWindow(self.hwnd);
                PostQuitMessage(0);
            }
            _ => {}
        }
    }

    fn report(&mut self, text: impl Into<String>, error: bool) {
        self.status = (text.into(), error);
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    fn entry(&self) -> Option<&Entry> {
        (!self.in_history)
            .then(|| self.selected.and_then(|id| self.entries.get(id)))
            .flatten()
    }

    fn history_item(&self) -> Option<&Run> {
        self.in_history
            .then(|| self.selected.and_then(|id| self.runs.get(id)))
            .flatten()
    }

    fn selected_key(&self) -> Option<String> {
        self.entry()
            .map(|entry| entry.id.clone())
            .or_else(|| self.history_item().map(|run| run.id.to_string()))
    }

    unsafe fn reload(&mut self, keep_draft: bool) -> Result<()> {
        // Read the version first so an update during the reads is seen on the next tick.
        let revision = self.store.change_version()?;
        let key = keep_draft.then(|| self.selected_key()).flatten();
        let project = combo_text(self.controls.project);
        let category = combo_text(self.controls.category);
        let entries = self.store.entries()?;
        let runs = if self.in_history {
            self.store.history(1000, None)?
        } else {
            Vec::new()
        };
        self.entries = entries;
        self.runs = runs;
        self.card_colors = self.store.card_colors()?;
        let categories = self
            .entries
            .iter()
            .map(|entry| entry.category.as_str())
            .collect::<BTreeSet<_>>();
        let mut occupied = [false; CARD_PALETTE.len()];
        self.category_colors = categories
            .into_iter()
            .map(|category| {
                let first = category_palette_index(category);
                let index = (0..CARD_PALETTE.len())
                    .map(|offset| (first + offset) % CARD_PALETTE.len())
                    .find(|&index| !occupied[index])
                    .unwrap_or(first);
                occupied[index] = true;
                (category.to_owned(), index)
            })
            .collect();
        self.custom_categories = self.store.custom_categories()?;
        self.library_collections = self.store.library_collections()?;
        let membership = combo_text(self.controls.membership_category);
        let names: Vec<_> = self.custom_categories.keys().cloned().collect();
        fill_combo(
            self.controls.membership_category,
            None,
            &names,
            Some(&membership),
        );
        self.project_roots = self.store.project_roots()?.into_iter().collect();
        self.projects = unique(
            self.entries
                .iter()
                .filter(|entry| entry.project != LIBRARY_PROJECT)
                .map(|entry| entry.project.as_str())
                .chain(self.runs.iter().map(|run| run.project.as_str()))
                .chain(self.project_roots.keys().map(String::as_str)),
        );
        fill_combo(
            self.controls.project,
            Some(ALL_PROJECTS),
            &self.projects,
            Some(&project),
        );
        self.fill_categories(Some(&category));
        self.refresh_rows(key.as_deref(), keep_draft);
        self.revision = revision;
        Ok(())
    }

    unsafe fn fill_categories(&mut self, selection: Option<&str>) {
        if self.in_library {
            self.categories.clone_from(&self.library_collections);
            self.native_category_count = self.categories.len();
            fill_combo(
                self.controls.category,
                Some("Todas las colecciones"),
                &self.categories,
                selection,
            );
            return;
        }
        let project = index(self.controls.project, CB_GETCURSEL)
            .and_then(|id| id.checked_sub(1))
            .and_then(|id| self.projects.get(id));
        self.categories = unique(
            self.entries
                .iter()
                .filter(|entry| entry.project != LIBRARY_PROJECT)
                .map(|entry| (&entry.project, entry.category.as_str()))
                .chain(
                    self.runs
                        .iter()
                        .map(|run| (&run.project, run.category.as_str())),
                )
                .filter(|(name, _)| project.is_none_or(|project| project == *name))
                .map(|(_, category)| category),
        );
        self.native_category_count = self.categories.len();
        if !self.in_history {
            self.categories.extend(
                self.custom_categories
                    .keys()
                    .map(|name| format!("Personalizada · {name}")),
            );
        }
        fill_combo(
            self.controls.category,
            Some(ALL_CATEGORIES),
            &self.categories,
            selection,
        );
    }

    unsafe fn refresh_rows(&mut self, key: Option<&str>, keep_draft: bool) {
        self.drag_source = None;
        let project = index(self.controls.project, CB_GETCURSEL)
            .and_then(|id| id.checked_sub(1))
            .and_then(|id| self.projects.get(id));
        let category_index =
            index(self.controls.category, CB_GETCURSEL).and_then(|id| id.checked_sub(1));
        let category = category_index
            .filter(|&id| id < self.native_category_count)
            .and_then(|id| self.categories.get(id));
        let members = category_index
            .and_then(|id| id.checked_sub(self.native_category_count))
            .and_then(|id| self.custom_categories.values().nth(id));
        let search = searchable(&get_text(self.controls.search));
        let matches = |name: &str, group: &str, fields: &[&str]| {
            (if self.in_library {
                name == LIBRARY_PROJECT
            } else {
                (self.in_history || name != LIBRARY_PROJECT)
                    && project.is_none_or(|value| value == name)
            }) && category.is_none_or(|value| value == group)
                && (search.is_empty()
                    || fields
                        .iter()
                        .any(|field| searchable(field).contains(&search)))
        };
        self.rows = if self.in_history {
            self.runs
                .iter()
                .enumerate()
                .filter(|(_, run)| {
                    matches(
                        &run.project,
                        &run.category,
                        &[
                            &run.title,
                            &run.resolved.command,
                            &run.resolved.cwd,
                            &run.category,
                            &run.project,
                        ],
                    )
                })
                .map(|(id, _)| id)
                .collect()
        } else {
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| {
                    members.is_none_or(|members| members.contains(&entry.id))
                        && matches(
                            &entry.project,
                            &entry.category,
                            &[
                                &entry.title,
                                &entry.command,
                                &entry.description,
                                &entry.category,
                                &entry.project,
                                &entry.tags.join(" "),
                            ],
                        )
                })
                .map(|(id, _)| id)
                .collect()
        };
        if !self.in_history
            && let Ok(order) = self.store.card_order(&self.card_order_scope())
        {
            let ranks: BTreeMap<_, _> = order
                .iter()
                .enumerate()
                .map(|(rank, id)| (id, rank))
                .collect();
            self.rows.sort_by_key(|&row| {
                ranks
                    .get(&self.entries[row].id)
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        let list = self.controls.list;
        let old_top = index(list, LB_GETTOPINDEX).unwrap_or_default();
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        let mut selected = None;
        for (row, id) in self.rows.iter().copied().enumerate() {
            let (label, same) = if self.in_history {
                (
                    &self.runs[id].title,
                    key == Some(self.runs[id].id.to_string().as_str()),
                )
            } else {
                (&self.entries[id].title, key == Some(&self.entries[id].id))
            };
            SendMessageW(list, LB_ADDSTRING, 0, wide(label).as_ptr() as LPARAM);
            if same {
                selected = Some(row);
            }
        }
        self.selected = self.rows.get(selected.unwrap_or_default()).copied();
        if self.selected.is_some() {
            SendMessageW(list, LB_SETCURSEL, selected.unwrap_or_default(), 0);
        }
        self.load_detail(keep_draft && selected.is_some());
        SendMessageW(
            list,
            LB_SETTOPINDEX,
            selected.map_or(0, |row| old_top.min(row)),
            0,
        );
        SendMessageW(list, WM_SETREDRAW, 1, 0);
        // Owner-draw messages must arrive after the window procedure releases
        // its mutable App borrow. UpdateWindow would dispatch them immediately.
        RedrawWindow(
            list,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME,
        );
    }

    unsafe fn edit_custom_category(&mut self, create: bool) -> Result<()> {
        ensure!(!self.in_history, "Abrí el catálogo para editar categorías");
        let name = if create {
            get_text(self.controls.category_name).trim().to_owned()
        } else {
            combo_text(self.controls.membership_category)
        };
        ensure!(!name.is_empty(), "Indicá una categoría personalizada");
        if self.in_library {
            self.store.create_library_collection(&name)?;
            set_text(self.controls.category_name, "");
            self.managing_categories = false;
            self.reload(false)?;
            self.fill_categories(Some(&name));
            self.refresh_rows(None, false);
            self.report(format!("Colección creada · {name}"), false);
            return Ok(());
        }
        let mut members = self.store.custom_categories()?;
        let message = if create {
            ensure!(
                !members
                    .keys()
                    .any(|existing| existing.to_lowercase() == name.to_lowercase()),
                "Ya existe esa categoría personalizada"
            );
            self.store.save_category(&name, &[])?;
            set_text(self.controls.category_name, "");
            "Categoría creada"
        } else {
            let entry = self.entry().context("Seleccioná un comando del catálogo")?;
            let members = members
                .get_mut(&name)
                .context("La categoría ya no existe")?;
            let message = if let Some(position) = members.iter().position(|id| id == &entry.id) {
                members.remove(position);
                "Comando quitado de la categoría"
            } else {
                members.push(entry.id.clone());
                "Comando agregado a la categoría"
            };
            self.store.save_category(&name, members)?;
            message
        };
        self.reload(true)?;
        let names: Vec<_> = self.custom_categories.keys().cloned().collect();
        fill_combo(self.controls.membership_category, None, &names, Some(&name));
        self.report(message, false);
        Ok(())
    }

    unsafe fn card_order_scope(&self) -> String {
        let project = index(self.controls.project, CB_GETCURSEL)
            .and_then(|id| id.checked_sub(1))
            .and_then(|id| self.projects.get(id));
        let category = index(self.controls.category, CB_GETCURSEL).and_then(|id| id.checked_sub(1));
        let custom = category.is_some_and(|id| id >= self.native_category_count);
        serde_json::json!([
            if self.in_library {
                Some(LIBRARY_PROJECT)
            } else {
                project.map(String::as_str)
            },
            category.and_then(|id| self.categories.get(id)),
            custom
        ])
        .to_string()
    }

    unsafe fn drag_card(&mut self, event: &DRAGLISTINFO) -> LRESULT {
        let list = self.controls.list;
        match event.uNotification {
            DL_BEGINDRAG => {
                self.drag_source = None;
                if !self.in_history
                    && self.rows.len() > 1
                    && get_text(self.controls.search).trim().is_empty()
                {
                    self.drag_source = usize::try_from(LBItemFromPt(list, event.ptCursor, 0))
                        .ok()
                        .filter(|&row| row < self.rows.len());
                }
                self.drag_source.is_some() as LRESULT
            }
            DL_DRAGGING => {
                DrawInsert(self.hwnd, list, LBItemFromPt(list, event.ptCursor, 1));
                DL_MOVECURSOR as LRESULT
            }
            DL_DROPPED | DL_CANCELDRAG => {
                DrawInsert(self.hwnd, list, -1);
                let source = self.drag_source.take();
                let target = usize::try_from(LBItemFromPt(list, event.ptCursor, 0)).ok();
                if event.uNotification == DL_DROPPED
                    && let (Some(source), Some(target)) = (source, target)
                    && source != target
                    && source < self.rows.len()
                    && target < self.rows.len()
                {
                    let mut ids: Vec<_> = self
                        .rows
                        .iter()
                        .map(|&row| self.entries[row].id.clone())
                        .collect();
                    let id = ids.remove(source);
                    ids.insert(target, id);
                    match self.store.save_card_order(&self.card_order_scope(), &ids) {
                        Ok(()) => {
                            let key = self.selected_key();
                            self.refresh_rows(key.as_deref(), true);
                        }
                        Err(error) => self.report(format!("{error:#}"), true),
                    }
                }
                0
            }
            _ => 0,
        }
    }

    unsafe fn description_scope(&self, entry: &Entry) -> (String, String, bool) {
        let custom = index(self.controls.category, CB_GETCURSEL)
            .and_then(|id| id.checked_sub(self.native_category_count + 1))
            .and_then(|id| self.custom_categories.keys().nth(id));
        (
            entry.id.clone(),
            custom.unwrap_or(&entry.category).clone(),
            custom.is_some(),
        )
    }

    unsafe fn save_description(&self) -> Result<()> {
        let (id, category, custom) = self
            .description_target
            .as_ref()
            .context("Seleccioná un comando")?;
        self.store.save_category_description(
            id,
            category,
            *custom,
            &get_text(self.controls.description),
        )
    }

    unsafe fn load_detail(&mut self, keep_draft: bool) {
        let target = self.entry().map(|entry| self.description_scope(entry));
        if let Some((id, category, custom)) = target.as_ref()
            && (target != self.description_target || GetFocus() != self.controls.description)
        {
            let description = self.store.category_description(id, category, *custom);
            match description {
                Ok(value) => set_text(
                    self.controls.description,
                    value
                        .as_deref()
                        .unwrap_or(&self.entry().unwrap().description),
                ),
                Err(error) => {
                    set_text(
                        self.controls.description,
                        &self.entry().unwrap().description,
                    );
                    self.report(format!("{error:#}"), true);
                }
            }
        }
        self.description_target = target;
        if !keep_draft {
            self.parameter_page = 0;
            self.editing_directory = false;
        }
        if let Some(entry) = self.entry().cloned() {
            if keep_draft {
                self.preset
                    .values
                    .retain(|name, _| entry.variables.contains_key(name));
            } else {
                match self.store.preset(&entry) {
                    Ok(preset) => self.preset = preset,
                    Err(error) => {
                        self.preset = Preset::default();
                        self.report(format!("{error:#}"), true);
                    }
                }
            }
            let cwd = if shared_root(&entry) {
                self.preset
                    .values
                    .get("project_root")
                    .or(entry.variables["project_root"].default.as_ref())
                    .map_or("", String::as_str)
            } else {
                self.preset.cwd.as_deref().unwrap_or(&entry.cwd)
            };
            set_text(self.controls.cwd, cwd);
            self.load_parameters(Some(&entry));
        } else {
            self.load_parameters(None);
            self.preset = Preset::default();
            if let Some(run) = self.history_item() {
                set_text(self.controls.cwd, &run.resolved.cwd);
            }
        }
        SendMessageW(
            self.controls.cwd,
            EM_SETREADONLY,
            usize::from(self.in_history),
            0,
        );
        let mode = self.preset.console_mode.unwrap_or(ConsoleMode::Interactive);
        let selection = CONSOLE_MODES
            .iter()
            .position(|item| item.0 == mode)
            .unwrap_or(0);
        SendMessageW(self.controls.console_mode, CB_SETCURSEL, selection, 0);
        self.refresh_preview();
        self.layout();
    }

    unsafe fn load_parameters(&mut self, entry: Option<&Entry>) {
        let parameters = entry.map_or_else(Vec::new, |entry| {
            variable_names(entry)
                .into_iter()
                .map(|name| (name, &entry.variables[name]))
                .collect()
        });
        if self.parameter_fields.len() != parameters.len()
            || self
                .parameter_fields
                .iter()
                .zip(&parameters)
                .any(|(field, (name, variable))| {
                    &field.name != *name || field.choices != !variable.choices.is_empty()
                })
        {
            for field in self.parameter_fields.drain(..) {
                DestroyWindow(field.control);
            }
            for (row, (name, variable)) in parameters.iter().enumerate() {
                let choices = !variable.choices.is_empty();
                let (class, style) = if choices {
                    (w!("COMBOBOX"), WS_VSCROLL | CBS_DROPDOWNLIST as u32)
                } else {
                    (w!("EDIT"), ES_AUTOHSCROLL as u32)
                };
                let control = child(
                    self.hwnd,
                    PARAMETER_BASE + row,
                    class,
                    "",
                    WS_TABSTOP | style,
                    self.fonts.body,
                );
                if !choices {
                    SendMessageW(control, EM_SETMARGINS, 3, (8 << 16) | 8);
                }
                self.parameter_fields.push(ParameterField {
                    name: (*name).clone(),
                    label: String::new(),
                    choices,
                    control,
                });
            }
        }
        self.parameter_page = self
            .parameter_page
            .min(parameters.len().saturating_sub(1) / PARAMETERS_PER_PAGE);
        for (field, (name, variable)) in self.parameter_fields.iter_mut().zip(parameters) {
            field.label = if variable.label.is_empty() {
                name.clone()
            } else {
                variable.label.clone()
            };
            let value = self
                .preset
                .values
                .get(name)
                .or(variable.default.as_ref())
                .map(String::as_str);
            if field.choices {
                fill_combo(
                    field.control,
                    Some("Elegí una opción"),
                    &variable.choices,
                    value,
                );
            } else if get_text(field.control) != value.unwrap_or_default() {
                set_text(field.control, value.unwrap_or_default());
            }
        }
    }

    unsafe fn update_value(&mut self, name: String, value: String) {
        if let Some(variable) = self.entry().and_then(|entry| entry.variables.get(&name)) {
            if variable.default.as_ref() == Some(&value)
                || value.is_empty() && (variable.default.is_none() || !variable.choices.is_empty())
            {
                self.preset.values.remove(&name);
            } else {
                self.preset.values.insert(name, value);
            }
            self.refresh_preview();
        }
    }

    unsafe fn refresh_preview(&mut self) {
        let (preview, resolved, status) = if let Some(entry) = self.entry() {
            match entry.render(self.preset.cwd.as_deref(), &self.preset.values) {
                Ok(resolved) => {
                    let status = if Path::new(&resolved.cwd).is_absolute() {
                        (String::new(), false)
                    } else {
                        ("Ingresá una ruta absoluta para ejecutar".into(), true)
                    };
                    (resolved.command.clone(), Some(resolved), status)
                }
                Err(error) => {
                    let message =
                        if shared_root(entry) && get_text(self.controls.cwd).trim().is_empty() {
                            "Ingresá la carpeta del proyecto".to_owned()
                        } else {
                            error.to_string()
                        };
                    (entry.command.clone(), None, (message, true))
                }
            }
        } else if let Some(run) = self.history_item() {
            (
                run.resolved.command.clone(),
                Some(run.resolved.clone()),
                (run.error.clone().unwrap_or_default(), run.error.is_some()),
            )
        } else {
            (String::new(), None, (String::new(), false))
        };
        self.resolved = resolved;
        let runnable = self.entry().is_some()
            && self
                .resolved
                .as_ref()
                .is_some_and(|command| Path::new(&command.cwd).is_absolute());
        EnableWindow(self.controls.run, i32::from(runnable));
        let copy_caption = if self.resolved.is_some() {
            "Copiar comando"
        } else {
            "Copiar plantilla"
        };
        if get_text(self.controls.copy) != copy_caption {
            set_text(self.controls.copy, copy_caption);
        }
        let preview = preview.replace("\r\n", "\n").replace('\n', "\r\n");
        if get_text(self.controls.preview) != preview {
            set_text(self.controls.preview, &preview);
        }
        self.status = status;
        invalidate(self.hwnd);
    }

    unsafe fn launch(&mut self) -> Result<()> {
        if let Some((session, child)) = self.reusable_console.as_mut()
            && child.try_wait()?.is_some()
        {
            while let Some(id) = self.store.next_console_run(*session)? {
                self.store.finish(
                    id,
                    None,
                    Some("La consola se cerró antes de ejecutar el comando"),
                )?;
                self.store.clear_console_run(id)?;
            }
            self.reusable_console = None;
        }
        let entry = self.entry().cloned().context("Seleccioná un comando")?;
        let mut resolved = self.resolved.clone().context("Completá los parámetros")?;
        let path = Path::new(&resolved.cwd);
        ensure!(
            path.is_absolute() && path.is_dir(),
            "Elegí una ruta absoluta que exista"
        );
        resolved.cwd = path.to_string_lossy().into_owned();
        let helper = std::env::current_exe()?.with_file_name("cmdh.exe");
        ensure!(
            helper.is_file(),
            "cmdh.exe debe estar junto a command-helper.exe"
        );
        let id = self.store.start(&entry, &resolved, true)?;
        let mode = self.preset.console_mode.unwrap_or(ConsoleMode::Interactive);
        let argument = CONSOLE_MODES
            .iter()
            .find(|item| item.0 == mode)
            .map_or("interactive", |item| item.2);
        let message = if mode == ConsoleMode::Warp {
            if let Err(error) = self.open_in_warp(&helper, &resolved.cwd, id) {
                self.store.finish(id, None, Some(&format!("{error:#}")))?;
                return Err(error);
            }
            "Enviado a Warp"
        } else if mode == ConsoleMode::Reuse
            && let Some((session, _)) = self.reusable_console.as_ref()
        {
            if let Err(error) = self.store.queue_console_run(*session, id) {
                self.store.finish(id, None, Some(&error.to_string()))?;
                return Err(error).context("No se pudo enviar el comando a la consola abierta");
            }
            "Enviado a la consola"
        } else {
            let child = match Command::new(&helper)
                .args(["gui-run", &id.to_string(), "--console", argument])
                .creation_flags(0x0000_0010) // CREATE_NEW_CONSOLE
                .spawn()
            {
                Ok(child) => child,
                Err(error) => {
                    self.store.finish(id, None, Some(&error.to_string()))?;
                    return Err(error).context("No se pudo abrir la terminal");
                }
            };
            if mode == ConsoleMode::Reuse {
                self.reusable_console = Some((id, child));
            }
            "Terminal abierta"
        };
        match self.store.save_preset(&entry, &self.preset) {
            Ok(()) => self.report(format!("{message} · ejecución #{id}"), false),
            Err(error) => self.report(
                format!("{message} · ejecución #{id}. No se guardaron los valores: {error:#}"),
                true,
            ),
        }
        Ok(())
    }

    unsafe fn open_in_warp(&self, helper: &Path, cwd: &str, id: i64) -> Result<()> {
        let app_data = std::env::var_os("APPDATA").context("No se encontró APPDATA")?;
        let directory = Path::new(&app_data)
            .join("warp")
            .join("Warp")
            .join("data")
            .join("tab_configs");
        std::fs::create_dir_all(&directory).context("No se pudo preparar la pestaña de Warp")?;
        let stem = format!("command_helper_{}", uuid::Uuid::new_v4().simple());
        let config = directory.join(format!("{stem}.toml"));
        let quote = |path: &Path| {
            format!(
                "'{}'",
                path.to_string_lossy()
                    .replace('\'', "''")
                    .replace('‘', "‘‘")
                    .replace('’', "’’")
            )
        };
        let command = format!(
            "Remove-Item -LiteralPath {} -ErrorAction SilentlyContinue; $env:COMMAND_HELPER_DB = {}; & {} gui-run {id} --console close",
            quote(&config),
            quote(&data_path()?),
            quote(helper),
        );
        let document = format!(
            "name = \"Command Helper\"\n[[panes]]\nid = \"main\"\ntype = \"terminal\"\nshell = \"powershell.exe\"\ndirectory = {}\ncommands = [{}]\n",
            serde_json::to_string(cwd)?,
            serde_json::to_string(&command)?,
        );
        std::fs::write(&config, document)
            .context("No se pudo escribir la pestaña temporal de Warp")?;
        let uri = wide(&format!("warp://tab_config/{stem}"));
        let result = ShellExecuteW(
            self.hwnd,
            w!("open"),
            uri.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        if result as isize <= 32 {
            let _ = std::fs::remove_file(&config);
            anyhow::bail!(
                "Windows no pudo abrir Warp. Revisá que Warp esté instalado (código {})",
                result as isize
            );
        }
        Ok(())
    }

    unsafe fn pick_project_folder(hwnd: HWND) -> Result<Option<std::path::PathBuf>> {
        let mut path = [0_u16; MAX_PATH as usize];
        let mut display_name = [0_u16; MAX_PATH as usize];
        let picker = BROWSEINFOW {
            hwndOwner: hwnd,
            pszDisplayName: display_name.as_mut_ptr(),
            lpszTitle: w!("Seleccioná o escribí la carpeta del proyecto"),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_EDITBOX | BIF_NONEWFOLDERBUTTON,
            ..Default::default()
        };
        use windows_sys::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
        };
        ensure!(
            CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0,
            "No se pudo abrir el selector de carpetas"
        );
        let selection = SHBrowseForFolderW(&picker);
        if selection.is_null() {
            CoUninitialize();
            return Ok(None);
        }
        let valid = SHGetPathFromIDListW(selection, path.as_mut_ptr()) != 0;
        CoTaskMemFree(selection.cast());
        CoUninitialize();
        ensure!(valid, "No se pudo leer la ruta seleccionada");
        let end = path
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(path.len());
        let root = std::path::PathBuf::from(String::from_utf16(&path[..end])?);
        Ok(Some(root))
    }

    unsafe fn configure_agent(&mut self, root: std::path::PathBuf) -> Result<std::path::PathBuf> {
        ensure!(root.is_dir(), "La carpeta seleccionada no existe");
        let helper = std::env::current_exe()?.with_file_name("cmdh.exe");
        ensure!(
            helper.is_file(),
            "cmdh.exe debe estar junto a command-helper.exe"
        );
        let quote = |value: &str| {
            value
                .replace('\'', "''")
                .replace('‘', "‘‘")
                .replace('’', "’’")
        };
        let helper = quote(&helper.to_string_lossy());
        let db = quote(&data_path()?.to_string_lossy());
        let project = root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Este proyecto");
        let roots = self.store.project_roots()?;
        let project =
            if let Some((name, _)) = roots.iter().find(|(_, path)| Path::new(path) == root) {
                name.clone()
            } else if roots.iter().any(|(name, _)| name == project) {
                format!("{project} ({})", root.display())
            } else {
                project.to_owned()
            };
        let project_arg = quote(&project);
        let cwd = quote(&root.to_string_lossy());
        let block = format!(
            r#"## Command Helper

Command Helper conserva un historial de cómo se desarrolla y verifica este proyecto. El catálogo reúne comandos reutilizables por proyecto y categoría para que otra persona o agente pueda repetirlos. El historial conserva lo que realmente se ejecutó, incluso si el comando se repitió o falló.

### Registrar comandos

Registrá cada comando de terminal, incluidas lecturas, inspecciones, instalaciones, compilaciones, pruebas, diagnósticos y reintentos. Usá `capture` en la misma llamada que ejecuta el comando. Registra el intento antes de ejecutarlo y devuelve su código de salida.

Usá el nombre de proyecto de los ejemplos y elegí la categoría según el propósito. Algunas categorías son Git y versiones, Compilación, Verificación, Inspección, Dependencias y Diagnóstico. Indicá el directorio real en `--cwd` y el shell real en `--shell` (`powershell`, `pwsh`, `cmd` o `bash`). Los ejemplos usan la raíz del proyecto.

```powershell
$env:COMMAND_HELPER_DB = '{db}'
& '{helper}' capture --project '{project_arg}' --cwd '{cwd}' --shell powershell --category 'Inspección' --command 'Get-ChildItem'
```

Para comandos multilínea o con comillas complejas, usá `--command-file` con un archivo UTF-8. Usá `--command-file -` si enviás el texto por la entrada estándar.

Si otra herramienta ya ejecutó un comando, o si la CLI no estaba disponible en ese momento, registralo con `record` cuando puedas. Conservá el texto exacto, el shell y el directorio efectivo. Incluí `--exit-code` si conocés el resultado. `record` guarda el intento sin volver a ejecutarlo.

```powershell
$env:COMMAND_HELPER_DB = '{db}'
& '{helper}' record --project '{project_arg}' --cwd '{cwd}' --shell powershell --category 'Verificación' --exit-code 1 --command 'cargo test'
```

Las llamadas a APIs y las ediciones que no ejecutan un comando de shell quedan fuera del registro. Registrá las llamadas administrativas de `cmdh` solo cuando formen parte de lo que estás probando.

### Reutilizar comandos

Consultá el catálogo con `list` y las ejecuciones recientes con `history`, usando `--project` para ver este proyecto. Para convertir una entrada repetida en plantilla, exportala con `show`, conservá su `id`, editá sus parámetros y cargala con `put`. El historial mantiene los valores efectivos de cada ejecución. Reservá `--id` en `capture` y `record` para asociar variantes a una entrada conocida.

Pasá credenciales y otros secretos mediante variables de entorno del shell y guardá únicamente la referencia en el comando.

"#
        );
        let agent = root.join(AGENT_FILE);
        let (start, end) = (AGENT_START, AGENT_END);
        let managed = format!("{start}\n{}{end}", block.trim_start());
        let existing = match std::fs::read_to_string(&agent) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error).context("No se pudo leer COMMAND_HELPER_AGENT.md"),
        };
        if let Some(existing) = existing {
            let (before, remainder) = existing
                .split_once(start)
                .context("COMMAND_HELPER_AGENT.md ya existe y pertenece al proyecto")?;
            let (_, after) = remainder
                .split_once(end)
                .context("La sección de Command Helper está incompleta")?;
            let updated = format!("{before}{managed}{after}");
            if updated != existing {
                std::fs::write(&agent, updated)?;
            }
        } else {
            use std::io::Write;
            writeln!(std::fs::File::create_new(&agent)?, "{managed}")?;
        }
        self.store
            .register_project(&project, &root.to_string_lossy())?;
        self.in_history = false;
        set_text(self.controls.search, "");
        self.reload(false)?;
        fill_combo(
            self.controls.project,
            Some(ALL_PROJECTS),
            &self.projects,
            Some(&project),
        );
        self.fill_categories(None);
        self.refresh_rows(None, false);
        Ok(agent)
    }

    unsafe fn unlink_project(&mut self) -> Result<()> {
        let name = index(self.controls.project, CB_GETCURSEL)
            .and_then(|id| id.checked_sub(1))
            .and_then(|id| self.projects.get(id))
            .context("Seleccioná el proyecto que querés desasociar")?;
        let (_, root) = self
            .store
            .project_roots()?
            .into_iter()
            .find(|(project, _)| project == name)
            .context("El proyecto seleccionado no tiene una carpeta asociada")?;
        let file = Path::new(&root).join(AGENT_FILE);
        match std::fs::read_to_string(&file) {
            Ok(text) => {
                if let Some((before, rest)) = text.split_once(AGENT_START) {
                    let (_, after) = rest
                        .split_once(AGENT_END)
                        .context("La sección de Command Helper está incompleta")?;
                    let remaining = format!("{before}{after}");
                    if remaining.trim().is_empty() {
                        std::fs::remove_file(&file)?;
                    } else {
                        std::fs::write(&file, remaining)?;
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("No se pudo leer {}", file.display()));
            }
        }
        self.store.unregister_project(name)?;
        self.reload(false)?;
        Ok(())
    }

    unsafe fn open(&mut self) {
        let action = if IsIconic(self.hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        ShowWindow(self.hwnd, action);
        SetForegroundWindow(self.hwnd);
        if self
            .store
            .change_version()
            .is_ok_and(|version| version != self.revision)
            && let Err(error) = self.reload(true)
        {
            self.report(format!("{error:#}"), true);
        }
        invalidate(self.hwnd);
    }

    unsafe fn tray(&self, operation: u32) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        let tip = wide("Command Helper");
        data.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(operation, &data) != 0
    }

    unsafe fn tray_menu(&self) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, TRAY_OPEN, w!("Abrir Command Helper"));
        AppendMenuW(menu, MF_STRING, TRAY_EXIT, w!("Salir"));
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(self.hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            self.hwnd,
            null(),
        );
        DestroyMenu(menu);
        if command != 0 {
            PostMessageW(self.hwnd, WM_COMMAND, command as usize, 0);
        }
        PostMessageW(self.hwnd, WM_NULL, 0, 0);
    }
}

unsafe fn show_actions_menu(hwnd: HWND, anchor: HWND, in_history: bool, in_library: bool) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let checked = |active| if active { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(
        menu,
        MF_STRING | checked(!in_history && !in_library),
        CATALOG,
        w!("Catálogo"),
    );
    AppendMenuW(
        menu,
        MF_STRING | checked(in_library),
        LIBRARY,
        w!("Biblioteca personal"),
    );
    AppendMenuW(
        menu,
        MF_STRING | checked(in_history),
        HISTORY,
        w!("Historial"),
    );
    if !in_library {
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, SETUP, w!("Configurar agente"));
        AppendMenuW(menu, MF_STRING, UNLINK, w!("Desasociar proyecto"));
    }
    let command = track_anchored_menu(hwnd, anchor, menu);
    if command != 0 {
        PostMessageW(hwnd, WM_COMMAND, command, 0);
    }
}

unsafe fn show_card_color_menu(
    hwnd: HWND,
    anchor: HWND,
    selected: usize,
) -> Option<Option<&'static str>> {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    let flags = |id| {
        MF_STRING
            | if selected == id {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            }
    };
    AppendMenuW(
        menu,
        flags(DEFAULT_CARD_COLOR),
        DEFAULT_CARD_COLOR,
        w!("Color de la categoría"),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    for (index, &(_, label, _)) in CARD_PALETTE.iter().enumerate() {
        let id = CARD_COLOR_BASE + index;
        AppendMenuW(menu, flags(id), id, label);
    }
    let command = track_anchored_menu(hwnd, anchor, menu);
    if command == DEFAULT_CARD_COLOR {
        Some(None)
    } else {
        command
            .checked_sub(CARD_COLOR_BASE)
            .and_then(|index| CARD_PALETTE.get(index))
            .map(|item| Some(item.0))
    }
}

unsafe fn track_anchored_menu(hwnd: HWND, anchor: HWND, menu: HMENU) -> usize {
    let mut bounds = RECT::default();
    if GetWindowRect(anchor, &mut bounds) == 0 {
        DestroyMenu(menu);
        return 0;
    }
    let command = TrackPopupMenu(
        menu,
        TPM_RIGHTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        bounds.right,
        bounds.bottom,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);
    command as usize
}

impl Controls {
    unsafe fn new(hwnd: HWND, fonts: &Fonts) -> Self {
        let button = |id, label| {
            child(
                hwnd,
                id,
                w!("BUTTON"),
                label,
                WS_TABSTOP | BS_OWNERDRAW as u32,
                fonts.bold,
            )
        };
        let edit = |id, style, font| child(hwnd, id, w!("EDIT"), "", WS_TABSTOP | style, font);
        let combo = |id| {
            child(
                hwnd,
                id,
                w!("COMBOBOX"),
                "",
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                fonts.body,
            )
        };
        let actions_menu = button(ACTIONS_MENU, "Menú de acciones");
        let card_color = button(CARD_COLOR_MENU, "Color de tarjeta");
        let new_command = button(NEW_COMMAND, "Nuevo comando");
        let edit_command = button(EDIT_COMMAND, "Editar comando");
        let save_library = button(SAVE_LIBRARY, "Guardar en biblioteca");
        let project = combo(PROJECT);
        let search = edit(SEARCH, ES_AUTOHSCROLL as u32, fonts.body);
        let category = combo(CATEGORY);
        let manage_categories = button(MANAGE_CATEGORIES, "Gestionar categorías");
        let category_name = edit(CATEGORY_NAME, ES_AUTOHSCROLL as u32, fonts.body);
        let new_category = button(NEW_CATEGORY, "Crear categoría");
        let membership_category = combo(MEMBERSHIP_CATEGORY);
        let membership = button(MEMBERSHIP, "Agregar / quitar");
        let list = child(
            hwnd,
            LIST,
            w!("LISTBOX"),
            "",
            WS_TABSTOP
                | WS_VSCROLL
                | LBS_NOTIFY as u32
                | LBS_OWNERDRAWFIXED as u32
                | LBS_HASSTRINGS as u32
                | LBS_NOINTEGRALHEIGHT as u32,
            fonts.body,
        );
        let description = edit(DESCRIPTION, ES_AUTOHSCROLL as u32, fonts.body);
        SendMessageW(
            description,
            EM_SETCUEBANNER,
            0,
            w!("Descripción · Enter para guardar") as LPARAM,
        );
        let cwd = edit(CWD, ES_AUTOHSCROLL as u32, fonts.body);
        let edit_directory = button(EDIT_DIRECTORY, "Cambiar directorio");
        let next_parameters = button(NEXT_PARAMETERS, "Siguientes parámetros");
        let preview = edit(
            PREVIEW,
            WS_TABSTOP
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_READONLY as u32
                | ES_AUTOVSCROLL as u32,
            fonts.code,
        );
        let save = button(SAVE, "Guardar valores");
        let copy = button(COPY, "Copiar");
        let run = button(RUN, "Ejecutar");
        let console_mode = combo(CONSOLE_MODE);
        fill_combo(
            console_mode,
            None,
            &CONSOLE_MODES.map(|(_, label, _)| label.to_owned()),
            None,
        );
        MakeDragList(list);
        SendMessageW(
            category_name,
            EM_SETCUEBANNER,
            0,
            w!("Nueva categoría…") as LPARAM,
        );
        SendMessageW(search, EM_SETCUEBANNER, 0, w!("Buscar comandos…") as LPARAM);
        SendMessageW(
            cwd,
            EM_SETCUEBANNER,
            0,
            w!("Directorio de trabajo") as LPARAM,
        );
        for control in [search, cwd, preview, category_name, description] {
            SendMessageW(control, EM_SETMARGINS, 3, (8 << 16) | 8);
        }
        Self {
            description,
            project,
            category,
            search,
            list,
            cwd,
            edit_directory,
            preview,
            manage_categories,
            next_parameters,
            actions_menu,
            card_color,
            new_command,
            edit_command,
            save_library,
            copy,
            run,
            console_mode,
            save,
            category_name,
            new_category,
            membership_category,
            membership,
        }
    }
}

unsafe fn child(
    parent: HWND,
    id: usize,
    class: PCWSTR,
    label: &str,
    style: u32,
    font: HFONT,
) -> HWND {
    let control = CreateWindowExW(
        0,
        class,
        wide(label).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        0,
        0,
        parent,
        id as HMENU,
        GetModuleHandleW(null()),
        null(),
    );
    SendMessageW(control, WM_SETFONT, font as WPARAM, 1);
    SetWindowTheme(control, w!("DarkMode_Explorer"), null());
    control
}

struct Layout {
    width: i32,
    height: i32,
    right: i32,
}

impl App {
    unsafe fn dimensions(&self) -> Layout {
        let mut rect = RECT::default();
        GetClientRect(self.hwnd, &mut rect);
        let width = rect.right * 96 / self.dpi;
        let height = rect.bottom * 96 / self.dpi;
        let right = (width * 34 / 100).clamp(298, 390);
        Layout {
            width,
            height,
            right,
        }
    }

    fn list_top(&self) -> i32 {
        if self.in_history {
            285
        } else if self.managing_categories {
            if self.in_library { 372 } else { 386 }
        } else {
            316
        }
    }

    fn preview_top(&self) -> i32 {
        let rows = self
            .parameter_fields
            .len()
            .min(PARAMETERS_PER_PAGE)
            .div_ceil(2);
        if rows == 0 {
            302
        } else {
            328 + rows as i32 * 56
        }
    }

    unsafe fn directory_summary(&self) -> String {
        let path = self.resolved.as_ref().map_or_else(
            || get_text(self.controls.cwd),
            |command| command.cwd.clone(),
        );
        if path.trim().is_empty() {
            return "Directorio sin configurar".into();
        }
        let normalized = path.replace('\\', "/");
        if let Some(root) = self
            .entry()
            .and_then(|entry| self.project_roots.get(&entry.project))
        {
            let root = root.replace('\\', "/");
            let root = root.trim_end_matches('/');
            let current = normalized.trim_end_matches('/');
            if current.eq_ignore_ascii_case(root) {
                return "Carpeta del proyecto".into();
            }
            if let Some(prefix) = current.get(..root.len())
                && prefix.eq_ignore_ascii_case(root)
                && let Some(relative) = current[root.len()..].strip_prefix('/')
            {
                return format!("Carpeta del proyecto / {relative}");
            }
        }
        format!("Directorio: {path}")
    }

    unsafe fn layout(&self) {
        if self.controls.list.is_null() {
            return;
        }
        let Layout {
            width,
            height,
            right,
        } = self.dimensions();
        let panel = right + 22;
        let col = panel + 24;
        let content = width - col - 47;
        if width <= 0 || height <= 0 {
            return;
        }
        let mut placements = Vec::with_capacity(32);
        let mut place = |control, x, y, w: i32, h: i32| {
            placements.push((
                control,
                scale(self.dpi, x),
                scale(self.dpi, y),
                scale(self.dpi, w.max(1)),
                scale(self.dpi, h.max(1)),
            ));
        };
        let visible = |control, show| {
            if (GetWindowLongPtrW(control, GWL_STYLE) as u32 & WS_VISIBLE != 0) != show {
                ShowWindow(control, if show { SW_SHOWNA } else { SW_HIDE });
            }
        };
        let selected = self.selected.is_some();
        let catalog_item = selected && !self.in_history;
        place(self.controls.actions_menu, width - 74, 34, 44, 38);
        place(self.controls.new_command, width - 534, 34, 134, 38);
        visible(self.controls.new_command, !self.in_history);
        place(self.controls.card_color, col + content - 154, 146, 154, 28);
        visible(self.controls.card_color, catalog_item);
        place(self.controls.project, width - 326, 41, 240, 220);
        visible(self.controls.project, !self.in_library);
        place(self.controls.search, 30, 150, right - 32, 32);
        place(self.controls.category, 30, 211, right - 32, 220);
        place(self.controls.manage_categories, 30, 249, right - 32, 29);
        visible(self.controls.manage_categories, !self.in_history);
        let manage_caption = if self.in_library && self.managing_categories {
            "Cancelar nueva colección"
        } else if self.in_library {
            "Nueva colección"
        } else if self.managing_categories {
            "Ocultar gestión de categorías"
        } else {
            "Gestionar categorías"
        };
        if get_text(self.controls.manage_categories) != manage_caption {
            set_text(self.controls.manage_categories, manage_caption);
        }
        let list_top = self.list_top();
        place(
            self.controls.list,
            30,
            list_top,
            right - 32,
            height - list_top - 38,
        );
        let category_form_y = if self.in_library { 308 } else { 284 };
        place(
            self.controls.category_name,
            30,
            category_form_y,
            right - 170,
            28,
        );
        place(
            self.controls.new_category,
            right - 132,
            category_form_y - 1,
            130,
            30,
        );
        place(self.controls.membership_category, 30, 320, right - 170, 190);
        place(self.controls.membership, right - 132, 319, 130, 30);
        for control in [
            self.controls.category_name,
            self.controls.new_category,
            self.controls.membership_category,
            self.controls.membership,
        ] {
            visible(
                control,
                !self.in_history
                    && self.managing_categories
                    && (!self.in_library
                        || control == self.controls.category_name
                        || control == self.controls.new_category),
            );
        }
        let create_caption = if self.in_library {
            "Crear colección"
        } else {
            "Crear categoría"
        };
        if get_text(self.controls.new_category) != create_caption {
            set_text(self.controls.new_category, create_caption);
        }
        let path_width = if self.in_history {
            content
        } else {
            content - 172
        };
        place(self.controls.cwd, col + 1, 242, path_width - 2, 28);
        place(
            self.controls.edit_directory,
            col + content - 160,
            242,
            160,
            28,
        );
        let directory_caption = if self.editing_directory {
            "Listo"
        } else {
            "Cambiar directorio"
        };
        if get_text(self.controls.edit_directory) != directory_caption {
            set_text(self.controls.edit_directory, directory_caption);
        }
        place(self.controls.description, col + 1, 203, content - 2, 27);
        visible(self.controls.description, self.entry().is_some());
        let page_start = self.parameter_page * PARAMETERS_PER_PAGE;
        let columns = (content - 16) / 2;
        for (index, field) in self.parameter_fields.iter().enumerate() {
            let slot = index
                .checked_sub(page_start)
                .filter(|&slot| slot < PARAMETERS_PER_PAGE);
            if let Some(slot) = slot {
                let x = col + (slot % 2) as i32 * (columns + 16);
                let y = 326 + (slot / 2) as i32 * 56;
                place(
                    field.control,
                    x + 1,
                    y,
                    columns - 2,
                    if field.choices { 180 } else { 28 },
                );
            }
            visible(field.control, catalog_item && slot.is_some());
        }
        let preview_top = self.preview_top();
        place(
            self.controls.preview,
            col + 1,
            preview_top,
            content - 2,
            height - 140 - preview_top,
        );
        place(
            self.controls.next_parameters,
            col + content - 180,
            276,
            180,
            27,
        );
        place(self.controls.save, col, height - 107, 148, 39);
        place(self.controls.save_library, col, height - 137, 150, 27);
        visible(self.controls.save_library, catalog_item && !self.in_library);
        let edit_x = if self.in_library { col } else { col + 157 };
        place(self.controls.edit_command, edit_x, height - 137, 120, 27);
        visible(self.controls.edit_command, catalog_item);
        let copy_x = if catalog_item {
            width - 297
        } else {
            width - 199
        };
        place(self.controls.copy, copy_x, height - 107, 150, 39);
        place(self.controls.run, width - 137, height - 107, 88, 39);
        place(
            self.controls.console_mode,
            width - 269,
            height - 136,
            220,
            140,
        );
        visible(
            self.controls.cwd,
            selected && (self.in_history || self.editing_directory),
        );
        visible(self.controls.edit_directory, catalog_item);
        visible(self.controls.preview, selected);
        visible(
            self.controls.next_parameters,
            catalog_item && self.parameter_fields.len() > PARAMETERS_PER_PAGE,
        );
        visible(self.controls.copy, selected);
        visible(self.controls.run, catalog_item);
        visible(self.controls.console_mode, catalog_item);
        visible(self.controls.save, catalog_item);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOCOPYBITS;
        let mut batch = BeginDeferWindowPos(placements.len() as i32);
        for &(control, x, y, width, height) in &placements {
            if batch.is_null() {
                break;
            }
            batch = DeferWindowPos(batch, control, null_mut(), x, y, width, height, flags);
        }
        if batch.is_null() || EndDeferWindowPos(batch) == 0 {
            for (control, x, y, width, height) in placements {
                SetWindowPos(control, null_mut(), x, y, width, height, flags);
            }
        }
        // Layout suppresses automatic repaint. Erase the preview's entire client area.
        RedrawWindow(
            self.controls.preview,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE,
        );
        invalidate(self.hwnd);
    }

    unsafe fn paint(&self) {
        let mut paint = PAINTSTRUCT::default();
        let target = BeginPaint(self.hwnd, &mut paint);
        let Layout {
            width,
            height,
            right,
        } = self.dimensions();
        if width < 1 || height < 1 {
            EndPaint(self.hwnd, &paint);
            return;
        }
        let dc = CreateCompatibleDC(target);
        let buffer = CreateCompatibleBitmap(
            target,
            scale(self.dpi, width).max(paint.rcPaint.right),
            scale(self.dpi, height).max(paint.rcPaint.bottom),
        );
        if dc.is_null() || buffer.is_null() {
            self.paint_content(target, width, height, right);
        } else {
            let previous = SelectObject(dc, buffer);
            self.paint_content(dc, width, height, right);
            BitBlt(
                target,
                paint.rcPaint.left,
                paint.rcPaint.top,
                paint.rcPaint.right - paint.rcPaint.left,
                paint.rcPaint.bottom - paint.rcPaint.top,
                dc,
                paint.rcPaint.left,
                paint.rcPaint.top,
                SRCCOPY,
            );
            SelectObject(dc, previous);
        }
        if !buffer.is_null() {
            DeleteObject(buffer);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        EndPaint(self.hwnd, &paint);
    }

    unsafe fn paint_content(&self, dc: HDC, width: i32, height: i32, right: i32) {
        let area = |x, y, w, h| rect(self.dpi, x, y, w, h);
        let label = |value: &str, x, y, w| {
            draw_text(dc, self.fonts.small, MUTED, value, area(x, y, w, 21), LINE);
        };
        fill(dc, area(0, 0, width + 2, height + 2), BG);
        fill(dc, area(0, 104, width + 2, 1), BORDER);
        rounded(
            dc,
            area(30, 29, 47, 47),
            11,
            self.dpi,
            ICON_BACKGROUND,
            ICON_BACKGROUND,
        );
        draw_text(
            dc,
            self.fonts.bold,
            ACCENT,
            ">_",
            area(30, 29, 47, 47),
            LINE | DT_CENTER,
        );
        draw_text(
            dc,
            self.fonts.hero,
            TEXT,
            "Command Helper",
            area(91, 23, (width - 635).max(225), 39),
            LINE,
        );
        label(
            if self.in_library {
                "Biblioteca personal"
            } else if self.in_history {
                "Historial de ejecuciones"
            } else {
                "Catálogo de comandos"
            },
            93,
            64,
            width - 340,
        );
        if !self.in_library {
            label("Proyecto", width - 390, 41, 60);
        }
        label("Buscar", 30, 124, right - 32);
        draw_text(
            dc,
            self.fonts.small,
            MUTED,
            "Ctrl+F",
            area(30, 124, right - 32, 21),
            LINE | DT_RIGHT,
        );
        label(
            if self.in_library {
                "Colección"
            } else {
                "Categoría"
            },
            30,
            187,
            right - 32,
        );
        rounded(
            dc,
            area(29, 149, right - 30, 34),
            4,
            self.dpi,
            INPUT,
            if GetFocus() == self.controls.search {
                ACCENT
            } else {
                BORDER
            },
        );
        if self.managing_categories && !self.in_history {
            let y = if self.in_library {
                label("Nombre de la colección", 30, 283, right - 32);
                308
            } else {
                284
            };
            rounded(
                dc,
                area(29, y - 1, right - 168, 30),
                4,
                self.dpi,
                INPUT,
                MUTED,
            );
        }
        let total = self.rows.len();
        let heading = match (self.in_history, total) {
            (true, 1) => "1 ejecución".to_owned(),
            (true, _) => format!("{total} ejecuciones"),
            (false, 1) => "1 comando".to_owned(),
            (false, _) => format!("{total} comandos"),
        };
        draw_text(
            dc,
            self.fonts.bold,
            TEXT,
            &heading,
            area(30, self.list_top() - 28, right - 32, 22),
            LINE,
        );
        let left = right + 22;
        let col = left + 24;
        let content = width - col - 47;
        rounded(
            dc,
            area(left, 121, width - left - 24, height - 158),
            14,
            self.dpi,
            PANEL,
            BORDER,
        );
        if self.selected.is_none() {
            let empty_project = !self.in_history
                && index(self.controls.project, CB_GETCURSEL)
                    .and_then(|id| id.checked_sub(1))
                    .and_then(|id| self.projects.get(id))
                    .is_some_and(|project| {
                        !self.entries.iter().any(|entry| &entry.project == project)
                    });
            let (title, hint) = if self.in_history
                && self.runs.is_empty()
                && get_text(self.controls.search).trim().is_empty()
            {
                (
                    "Todavía no hay ejecuciones",
                    "Los comandos ejecutados o registrados aparecerán acá.",
                )
            } else if empty_project {
                (
                    "El proyecto todavía no tiene comandos",
                    "Los comandos aparecerán cuando el agente los registre.",
                )
            } else {
                (
                    "No hay resultados",
                    "Probá otra búsqueda o cambiá los filtros.",
                )
            };
            draw_text(
                dc,
                self.fonts.title,
                TEXT,
                title,
                area(col, 153, content, 45),
                LINE,
            );
            label(hint, col, 206, content);
            draw_text(
                dc,
                self.fonts.small,
                if self.status.1 { ERROR } else { ACCENT },
                &self.status.0,
                area(col, 239, content, 24),
                LINE,
            );
            return;
        }
        let (name, shell, variables) = if let Some(entry) = self.entry() {
            (
                entry.title.as_str(),
                entry.shell.executable(),
                variable_names(entry).len(),
            )
        } else {
            let run = self.history_item().unwrap();
            (run.title.as_str(), run.resolved.shell.executable(), 0)
        };
        draw_text(
            dc,
            self.fonts.title,
            TEXT,
            name,
            area(
                col,
                140,
                if self.in_history {
                    content
                } else {
                    content - 166
                },
                37,
            ),
            LINE,
        );
        if let Some(run) = self.history_item() {
            let summary = format!("{}  ·  {}", local_time(&run.started_at), run_summary(run),);
            draw_text(
                dc,
                self.fonts.body,
                MUTED,
                &summary,
                area(col, 181, content, 31),
                LINE,
            );
        } else {
            label("Descripción", col, 180, content);
            draw_text(
                dc,
                self.fonts.small,
                MUTED,
                "Enter para guardar",
                area(col, 180, content, 21),
                LINE | DT_RIGHT,
            );
            rounded(dc, area(col, 202, content, 29), 4, self.dpi, INPUT, BORDER);
        }
        if self.in_history {
            label("Directorio de trabajo", col, 219, content);
            rounded(dc, area(col, 241, content, 30), 4, self.dpi, INPUT, BORDER);
        } else if self.editing_directory {
            rounded(
                dc,
                area(col, 241, content - 172, 30),
                4,
                self.dpi,
                INPUT,
                BORDER,
            );
        } else {
            label(&self.directory_summary(), col, 245, content - 172);
        }
        if !self.in_history && variables > 0 {
            let count = if variables == 1 {
                "1 parámetro".into()
            } else {
                format!("{variables} parámetros")
            };
            let pages = variables.div_ceil(PARAMETERS_PER_PAGE);
            let count = if pages > 1 {
                format!("{count} · Página {} de {pages}", self.parameter_page + 1)
            } else {
                count
            };
            label(&count, col, 280, content);
            let columns = (content - 16) / 2;
            let first = self.parameter_page * PARAMETERS_PER_PAGE;
            for (slot, field) in self
                .parameter_fields
                .iter()
                .skip(first)
                .take(PARAMETERS_PER_PAGE)
                .enumerate()
            {
                let x = col + (slot % 2) as i32 * (columns + 16);
                let y = 326 + (slot / 2) as i32 * 56;
                label(&field.label, x, y - 21, columns);
                if !field.choices {
                    rounded(dc, area(x, y - 1, columns, 30), 4, self.dpi, INPUT, BORDER);
                }
            }
        }
        {
            let top = self.preview_top();
            let preview_title = if self.in_history {
                "Comando registrado"
            } else if self.resolved.is_some() {
                "Comando resuelto"
            } else {
                "Plantilla"
            };
            label(preview_title, col, top - 23, content);
            draw_text(
                dc,
                self.fonts.small,
                ACCENT,
                shell,
                area(col, top - 23, content, 21),
                LINE | DT_RIGHT,
            );
            rounded(
                dc,
                area(col, top - 1, content, height - 138 - top),
                5,
                self.dpi,
                INPUT,
                BORDER,
            );
        }
        if !self.in_history {
            draw_text(
                dc,
                self.fonts.small,
                MUTED,
                "Modo de consola",
                area(width - 409, height - 136, 129, 25),
                LINE | DT_RIGHT,
            );
        }
        draw_text(
            dc,
            self.fonts.small,
            if self.status.1 { ERROR } else { ACCENT },
            &self.status.0,
            area(col, height - 63, content, 21),
            LINE,
        );
    }

    unsafe fn draw_item(&self, item: &DRAWITEMSTRUCT) {
        let id = item.CtlID as usize;
        let focused = item.itemState & ODS_FOCUS != 0;
        let rect = item.rcItem;
        let dc = item.hDC;
        if id == LIST {
            fill(dc, rect, BG);
            if let Some(&row) = self.rows.get(item.itemID as usize) {
                let selected = item.itemState & ODS_SELECTED != 0;
                let card = RECT {
                    bottom: rect.bottom - scale(self.dpi, 4),
                    ..rect
                };
                let (entry_id, category, title, meta, regular_font) = if self.in_history {
                    let run = &self.runs[row];
                    (
                        run.entry_id.as_str(),
                        run.category.as_str(),
                        run.title.as_str(),
                        format!("{}  ·  {}", run_summary(run), local_time(&run.started_at),),
                        true,
                    )
                } else {
                    let entry = &self.entries[row];
                    (
                        entry.id.as_str(),
                        entry.category.as_str(),
                        entry.title.as_str(),
                        entry.category.clone(),
                        entry.title != entry.command,
                    )
                };
                let category_index = self
                    .category_colors
                    .get(category)
                    .copied()
                    .unwrap_or_else(|| category_palette_index(category));
                let color = self
                    .card_colors
                    .get(entry_id)
                    .and_then(|saved| CARD_PALETTE.iter().find(|item| item.0 == saved))
                    .unwrap_or(&CARD_PALETTE[category_index])
                    .2;
                let background = card_tint(color, if selected { 22 } else { 10 });
                rounded(
                    dc,
                    card,
                    8,
                    self.dpi,
                    background,
                    if selected { TEXT } else { background },
                );
                fill(
                    dc,
                    RECT {
                        left: card.left + scale(self.dpi, 5),
                        right: card.left + scale(self.dpi, 8),
                        top: card.top + scale(self.dpi, 9),
                        bottom: card.bottom - scale(self.dpi, 9),
                    },
                    color,
                );
                let text_area = |offset, height| RECT {
                    left: rect.left + scale(self.dpi, 15),
                    right: rect.right - scale(self.dpi, 10),
                    top: rect.top + scale(self.dpi, offset),
                    bottom: rect.top + scale(self.dpi, offset + height),
                };
                draw_text(
                    dc,
                    if regular_font {
                        self.fonts.body
                    } else {
                        self.fonts.code
                    },
                    TEXT,
                    title,
                    text_area(5, 21),
                    LINE,
                );
                if focused {
                    let mut focus = card;
                    let inset = scale(self.dpi, 3);
                    InflateRect(&mut focus, -inset, -inset);
                    DrawFocusRect(dc, &focus);
                }
                draw_text(dc, self.fonts.small, color, &meta, text_area(26, 18), LINE);
            }
            return;
        }
        let accent = id == RUN
            && self
                .resolved
                .as_ref()
                .is_some_and(|resolved| Path::new(&resolved.cwd).is_absolute());
        let pressed = item.itemState & ODS_SELECTED != 0;
        let (bg, fg) = if pressed {
            (BORDER, TEXT)
        } else if accent {
            (ACCENT, INK)
        } else if id == RUN {
            (PANEL, MUTED)
        } else {
            (PANEL, TEXT)
        };
        fill(dc, rect, if id == ACTIONS_MENU { BG } else { PANEL });
        rounded(
            dc,
            rect,
            8,
            self.dpi,
            bg,
            if focused {
                ACCENT
            } else if accent {
                bg
            } else {
                BORDER
            },
        );
        if id == ACTIONS_MENU {
            let x = (rect.left + rect.right) / 2;
            let y = (rect.top + rect.bottom) / 2;
            let half_width = scale(self.dpi, 8);
            for offset in [-5, 0, 5] {
                let top = y + scale(self.dpi, offset);
                fill(
                    dc,
                    RECT {
                        left: x - half_width,
                        right: x + half_width,
                        top,
                        bottom: top + scale(self.dpi, 2),
                    },
                    fg,
                );
            }
        } else {
            draw_text(
                dc,
                self.fonts.bold,
                fg,
                &get_text(item.hwndItem),
                rect,
                LINE | DT_CENTER,
            );
        }
        if focused {
            let mut focus = rect;
            let inset = scale(self.dpi, 4);
            InflateRect(&mut focus, -inset, -inset);
            DrawFocusRect(dc, &focus);
        }
    }
}

const LINE: u32 = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;

impl Fonts {
    unsafe fn new(dpi: i32) -> Self {
        let font = |size, weight, face| {
            CreateFontW(
                -scale(dpi, size),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                OUT_DEFAULT_PRECIS.into(),
                CLIP_DEFAULT_PRECIS.into(),
                CLEARTYPE_QUALITY.into(),
                DEFAULT_PITCH.into(),
                face,
            )
        };
        Self {
            body: font(15, 400, w!("Segoe UI")),
            bold: font(15, 600, w!("Segoe UI")),
            small: font(13, 500, w!("Segoe UI")),
            hero: font(28, 650, w!("Segoe UI")),
            title: font(24, 600, w!("Segoe UI")),
            code: font(15, 400, w!("Consolas")),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for font in [
                self.body, self.bold, self.small, self.hero, self.title, self.code,
            ] {
                DeleteObject(font);
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.icon);
        }
    }
}

unsafe fn make_icon() -> HICON {
    // Draw the terminal mark in a 32px Windows icon with a transparent corner mask.
    let mut pixels = [[0_u8; 4]; 32 * 32];
    let mut mask = [0_u8; 32 * 4];
    for y in 0_usize..32 {
        for x in 0_usize..32 {
            let dx = x.abs_diff(15).saturating_sub(9);
            let dy = y.abs_diff(15).saturating_sub(9);
            if dx * dx + dy * dy > 32 {
                mask[(31 - y) * 4 + x / 8] |= 1 << (7 - x % 8);
                continue;
            }
            let arrow = (8..=13).contains(&x) && (y.abs_diff(15) + x).abs_diff(13) <= 1;
            let line = (16..=23).contains(&x) && (20..=22).contains(&y);
            pixels[(31 - y) * 32 + x] = if arrow || line {
                [197, 232, 105, 255]
            } else {
                [69, 63, 30, 255]
            };
        }
    }
    CreateIcon(
        GetModuleHandleW(null()),
        32,
        32,
        1,
        32,
        mask.as_ptr(),
        pixels.as_ptr().cast(),
    )
}

fn variable_names(entry: &Entry) -> Vec<&String> {
    let mut names: Vec<_> = entry
        .variables
        .keys()
        .filter(|name| !shared_root(entry) || name.as_str() != "project_root")
        .collect();
    names.sort_by_key(|name| name.as_str() != "project_root");
    names
}

fn shared_root(entry: &Entry) -> bool {
    entry.template
        && entry.cwd == "{{project_root}}"
        && entry
            .variables
            .get("project_root")
            .is_some_and(|variable| variable.choices.is_empty())
}

fn local_time(value: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|date| {
            date.with_timezone(&chrono::Local)
                .format("%d/%m · %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| value.to_owned())
}

fn run_summary(run: &Run) -> String {
    let status = status_name(&run.status);
    match run.exit_code {
        Some(code) => format!("{status} · código {code}"),
        None if run.status == "recorded" => "Sin código registrado".into(),
        None => status.into(),
    }
}

fn status_name(status: &str) -> &str {
    match status {
        "success" => "Completado",
        "failed" => "Falló",
        "error" => "Error al ejecutar",
        "running" => "En ejecución",
        "pending" => "Abriendo terminal",
        "recorded" => "Registrado",
        other => other,
    }
}

fn searchable(value: &str) -> String {
    value
        .to_lowercase()
        .replace('á', "a")
        .replace('é', "e")
        .replace('í', "i")
        .replace('ó', "o")
        .replace('ú', "u")
}

fn unique<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    values
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn category_palette_index(category: &str) -> usize {
    let hash = category.bytes().fold(2166136261u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16777619)
    });
    hash as usize % CARD_PALETTE.len()
}

fn card_tint(color: COLORREF, strength: u32) -> COLORREF {
    let channel = |shift: u32| {
        ((((PANEL >> shift) & 255) * (100 - strength) + ((color >> shift) & 255) * strength) / 100)
            as u8
    };
    rgb(channel(0), channel(8), channel(16))
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn scale(dpi: i32, logical: i32) -> i32 {
    (logical * dpi + 48) / 96
}

fn rect(dpi: i32, x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: scale(dpi, x),
        top: scale(dpi, y),
        right: scale(dpi, x + width),
        bottom: scale(dpi, y + height),
    }
}

unsafe fn invalidate(hwnd: HWND) {
    RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
}

unsafe fn fill(dc: HDC, rect: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &rect, brush);
    DeleteObject(brush);
}

unsafe fn rounded(dc: HDC, rect: RECT, radius: i32, dpi: i32, color: COLORREF, border: COLORREF) {
    let brush = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 1, border);
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen);
    let diameter = scale(dpi, radius * 2);
    RoundRect(
        dc,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        diameter,
        diameter,
    );
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(pen);
    DeleteObject(brush);
}

#[cfg(test)]
mod paint_tests {
    use super::*;

    #[test]
    fn input_colors_are_available_without_borrowing_window_state() {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            for message in [
                WM_CTLCOLORBTN,
                WM_CTLCOLOREDIT,
                WM_CTLCOLORSTATIC,
                WM_CTLCOLORLISTBOX,
            ] {
                SetTextColor(dc, rgb(0, 0, 0));
                SetBkColor(dc, rgb(255, 255, 255));
                SetDCBrushColor(dc, rgb(255, 255, 255));

                // These messages must work independently of the App RefCell.
                let brush = window_proc(null_mut(), message, dc as WPARAM, 0);
                assert_eq!(brush, GetStockObject(DC_BRUSH) as LRESULT);
                assert_eq!(GetTextColor(dc), TEXT);
                assert_eq!(GetBkColor(dc), INPUT);
                assert_eq!(GetDCBrushColor(dc), INPUT);
            }
            DeleteDC(dc);
        }
    }
}

unsafe fn draw_text(
    dc: HDC,
    font: HFONT,
    color: COLORREF,
    value: &str,
    mut rect: RECT,
    format: u32,
) {
    SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    let mut value = wide(value);
    DrawTextW(dc, value.as_mut_ptr(), -1, &mut rect, format);
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    SetWindowTextW(hwnd, wide(text).as_ptr());
}

unsafe fn get_text(hwnd: HWND) -> String {
    let mut value = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
    let written = GetWindowTextW(hwnd, value.as_mut_ptr(), value.len() as i32);
    String::from_utf16_lossy(&value[..written.max(0) as usize])
}

unsafe fn index(hwnd: HWND, msg: u32) -> Option<usize> {
    usize::try_from(SendMessageW(hwnd, msg, 0, 0)).ok()
}

unsafe fn combo_text(hwnd: HWND) -> String {
    let Some(id) = index(hwnd, CB_GETCURSEL) else {
        return String::new();
    };
    let length = SendMessageW(hwnd, CB_GETLBTEXTLEN, id, 0);
    if length < 0 {
        return String::new();
    }
    let mut text = vec![0; length as usize + 1];
    SendMessageW(hwnd, CB_GETLBTEXT, id, text.as_mut_ptr() as LPARAM);
    String::from_utf16_lossy(&text[..length as usize])
}

unsafe fn fill_combo(
    control: HWND,
    first: Option<&str>,
    values: &[String],
    selected: Option<&str>,
) {
    SendMessageW(control, CB_RESETCONTENT, 0, 0);
    let mut choice = 0;
    for (index, value) in first
        .into_iter()
        .chain(values.iter().map(String::as_str))
        .enumerate()
    {
        SendMessageW(control, CB_ADDSTRING, 0, wide(value).as_ptr() as LPARAM);
        if Some(value) == selected {
            choice = index;
        }
    }
    SendMessageW(control, CB_SETCURSEL, choice, 0);
}

unsafe fn copy(hwnd: HWND, text: &str) -> Result<()> {
    let text = wide(text);
    check(OpenClipboard(hwnd) != 0, "El portapapeles está ocupado")?;
    let result = (|| {
        check(EmptyClipboard() != 0, "No se pudo vaciar el portapapeles")?;
        let data = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()));
        check(!data.is_null(), "No se pudo reservar memoria para copiar")?;
        let ptr = GlobalLock(data).cast::<u16>();
        if ptr.is_null() {
            GlobalFree(data);
            anyhow::bail!("No se pudo acceder a la memoria del portapapeles");
        }
        ptr.copy_from_nonoverlapping(text.as_ptr(), text.len());
        GlobalUnlock(data);
        if SetClipboardData(13, data).is_null() {
            // CF_UNICODETEXT
            GlobalFree(data);
            anyhow::bail!("No se pudo copiar el comando");
        }
        Ok(())
    })();
    CloseClipboard();
    result
}

fn check(ok: bool, message: &str) -> Result<()> {
    if !ok {
        return Err(std::io::Error::last_os_error()).with_context(|| message.to_owned());
    }
    Ok(())
}
