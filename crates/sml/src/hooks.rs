use super::*;
use anyhow::anyhow;
use bytemuck::{Pod, Zeroable};
use encoding::{DecoderTrap, EncoderTrap, Encoding, all::WINDOWS_1252};
use rhexdump::rhexdump;
use sml_types::{CStrDisp, python::PyObject};
use std::{
    cell::LazyCell,
    ffi::{CStr, CString, c_char, c_int},
    ptr::NonNull,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize},
    },
    time::Instant,
};
use steam::STEAM;
use steamworks::{CSteamAPIContext, LobbyMatchList_t, rust_callback_create};
use tracing::info;
use windows::{Win32::Foundation::HWND, core::imp::HANDLE};

// TODO: clean up hooks

pub(crate) fn cprint(col: u32, s: &str) {
    let col = col.swap_bytes() >> 8;
    let func = unsafe {
        std::mem::transmute::<*const (), unsafe extern "C" fn(u32, *const i8, u8)>(rva::<()>(
            0xbcaa0,
        ))
    };
    let Ok(s) = CString::new(s) else {
        error!("Can't print {s:?}");
        return;
    };
    unsafe { func(col, s.as_ptr(), 0) };
}

#[sml_hook(0x2edda0, C, false)]
unsafe fn py_run_simple_string(code: CStrDisp) -> usize {
    original(code)
}

pub(crate) fn python(code: &str) {
    let Ok(code) = CString::new(code) else {
        error!("{code:?} contains nul bytes");
        return;
    };
    let code = code.as_c_str().as_ptr().into();
    unsafe { py_run_simple_string(code) };
}

pub(crate) fn render(command: &str) {
    let func = unsafe {
        std::mem::transmute::<*const (), unsafe extern "C" fn(*const c_char)>(rva::<()>(0x2302f0))
    };
    let Ok(command) = CString::new(command) else {
        error!("{command:?} contains nul bytes");
        return;
    };
    let command = command.as_c_str().as_ptr();
    unsafe { (func)(command) };
}

pub(crate) fn cmd(command: &str) {
    let Ok(command) = CString::new(command) else {
        error!("{command:?} contains nul bytes");
        return;
    };
    let command = command.as_c_str().as_ptr();
    unsafe { console_handler(command) };
}

#[instrument(err)]
pub(crate) fn initialize_hooks() -> Result<()> {
    for install in HOOK_INSTALLERS {
        (install)()?;
    }
    Ok(())
}

extern "C" fn on_lobby_created(param: *mut c_void) {
    use steam::STEAM;
    use steamworks::*;
    if param.is_null() {
        return;
    }
    let st = &*STEAM;
    let event = unsafe { &*(param as *const LobbyCreated_t) };
    if event.m_eResult == EResult::k_EResultOK {
        let lobby_id = CSteamID {
            m_steamid: CSteamID_SteamID_t {
                m_unAll64Bits: event.m_ulSteamIDLobby,
            },
        };
        let data = &SERVER_ENTRY.read();
        let entry: &ServerEntry = data;
        let raw_data: String = bytemuck::bytes_of(entry)
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect();
        let raw_data = CString::from_str(&raw_data).unwrap();
        let host_steam_id = CString::from_str(&format!("{}", st.me)).unwrap();
        dbg!(unsafe {
            st.api.SteamAPI_ISteamMatchmaking_SetLobbyData(
                st.mm as _,
                lobby_id,
                c"_server_entry".as_ptr(),
                raw_data.as_ptr(),
            )
        });
        dbg!(unsafe {
            st.api.SteamAPI_ISteamMatchmaking_SetLobbyData(
                st.mm as _,
                lobby_id,
                c"_host".as_ptr(),
                host_steam_id.as_ptr(),
            )
        });
    }
}

#[sml_hook(0x1a7a30, C)]
#[instrument(ret)]
unsafe fn init_steam(flag: u8) -> bool {
    use steamworks::*;
    let ret = original(flag);
    if !ret {
        return ret;
    }
    let ctx = rva::<CSteamAPIContext>(0x428a30).as_ref().unwrap();
    dbg!(ctx);
    // Additional callbacks
    return ret;
}

#[sml_hook(0x20c130, C)]
#[instrument]
unsafe fn console_handler(cmd: *const c_char) {
    crate::command::cprint(0x0, c"> ".as_ptr());
    crate::command::cprint(0x0, cmd);
    crate::command::cprint(0x0, c"\n".as_ptr());
    if let Ok(cmd) = CStr::from_ptr(cmd).to_str()
        && cmd.starts_with(',')
    {
        info!(cmd_res=?command::handle_command(cmd));
        return;
    }
    original(cmd)
}

fn print_logo() {
    const LOGO: [[&str; 3]; 5] = [
        [" SSSSS ", "MM    MM", "LL"],
        ["SS     ", "MMM  MMM", "LL"],
        [" SSSSS ", "MM MM MM", "LL"],
        ["     SS", "MM    MM", "LL"],
        [" SSSSS ", "MM    MM", "LLLLLLL"],
    ];
    cprint(0x000000, "\n");
    for [s, m, l] in LOGO {
        cprint(0xf00000, s);
        cprint(0x00f000, m);
        cprint(0x0000f0, l);
        cprint(0x000000, "\n");
    }
    for (key, library) in crate::PLUGINS.read().iter() {
        let name = match key.as_str() {
            "" => "<SML>",
            other => other,
        };
        let msg = format!("{name} -> {library:?}\n");
        cprint(0x0, &msg);
    }
}

#[sml_hook(0x192e10, stdcall)]
fn py_loaded() {
    original();
    let quick_console = read_file("Scripts/QuickConsole.py")
        .unwrap()
        .replace('\r', "");
    make_module("QuickConsole", &quick_console, "Scripts/QuickConsole.py");
}

#[sml_hook(0x2ee3f0, C)]
#[instrument]
unsafe fn py_initialize() {
    original();
    info!("Py_Initialize called!");
    let boot = include_str!("boot.py");
    let cstr = CString::new(boot).unwrap();
    let cmd = CStrDisp::from(cstr.as_ptr());
    info!(cmd=%cmd);
    print_logo();
    for (name, plugin) in PLUGINS.read().iter() {
        let ret = plugin.get::<unsafe extern "C" fn(*const ScrapModLoaderFFI)>("py_init");
        info!("PyInit for {name}: {ret:?}");
        if let Ok(py_init) = ret {
            let sml = get_sml();
            (py_init)(&sml)
        }
    }
}

#[sml_hook(0x20f0a0, C)]
unsafe fn parse_command_line(_p1: c_char, hwnd: HWND, _p2: c_char) {
    original(0, hwnd, 0);
    // Debug
    write_rva::<u32>(0x445d74, 10).unwrap();
    // EngineDebug
    write_rva::<u32>(0x4abcc4, 10).unwrap();
    // Alwaysflushlog
    write_rva::<u32>(0x446190, 1).unwrap();
    // Enable scenegraph console
    write_rva::<u32>(0x4abca8, 1).unwrap();
    // r_materiallog
    write_rva::<u32>(0x4adfa0, 1).unwrap();
    // py run parameter
    write_rva::<u32>(0x2ede08, 0x101).unwrap();
}

#[sml_hook(0x136b20, C)]
unsafe fn get_version() -> *const c_char {
    c"SML".as_ptr()
}

// ========================

#[derive(Debug)]
#[repr(C)]
struct cFilePackVtbl {
    /// +0x00  0x005307F0  returns 1 on success
    pub open:
        unsafe extern "thiscall" fn(this: *mut cFilePack, name: *const c_char, mode: u32) -> c_int,
    /// +0x04  0x0052FB30
    pub file_exists:
        unsafe extern "thiscall" fn(this: *mut cFilePack, name: *const c_char) -> c_int,
    /// +0x08  0x0052F940
    pub close: unsafe extern "thiscall" fn(this: *mut cFilePack) -> c_int,
    /// +0x0C  0x005312B0  bytes read
    pub read:
        unsafe extern "thiscall" fn(this: *mut cFilePack, dst: *mut c_void, len: usize) -> usize,
    /// +0x10  0x005313B0  bytes written
    pub write:
        unsafe extern "thiscall" fn(this: *mut cFilePack, src: *const c_void, len: usize) -> usize,
    /// +0x14  0x00531340  new absolute position, or -1
    pub seek: unsafe extern "thiscall" fn(this: *mut cFilePack, offset: i32) -> i32,
    /// +0x18  0x005302B0  current absolute position
    pub tell: unsafe extern "thiscall" fn(this: *mut cFilePack) -> i32,
    /// +0x1C  0x005313A0
    pub get_size: unsafe extern "thiscall" fn(this: *mut cFilePack) -> i32,
    /// +0x20  0x0052E6E0  scalar deleting destructor (deletes when flags & 1)
    pub destructor: unsafe extern "thiscall" fn(this: *mut cFilePack, flags: u8) -> *mut cFilePack,
}

#[derive(Debug)]
#[repr(C)]
struct cAbstractFile<'a> {
    vmt: &'a cFilePackVtbl,
    name: CStrDisp,
    mode: u32,
}

impl<'a> std::ops::Deref for cAbstractFile<'a> {
    type Target = &'a cFilePackVtbl;

    fn deref(&self) -> &Self::Target {
        &self.vmt
    }
}

impl<'a> Default for cAbstractFile<'a> {
    fn default() -> Self {
        Self {
            vmt: unsafe { rva::<cFilePackVtbl>(0x3ba924).as_ref().unwrap() },
            name: CStrDisp::null(),
            mode: 0,
        }
    }
}

#[derive(Debug, Default)]
#[repr(C)]
struct cFile<'a> {
    parent: cAbstractFile<'a>,
    file: *const (),
}

impl<'a> std::ops::Deref for cFile<'a> {
    type Target = cAbstractFile<'a>;

    fn deref(&self) -> &Self::Target {
        &self.parent
    }
}

#[derive(Debug, Default)]
#[repr(C)]
struct cFilePack<'a> {
    parent: cFile<'a>,
    start: i32,
    size: i32,
    index: i32,
}

impl<'a> std::ops::Deref for cFilePack<'a> {
    type Target = cFile<'a>;

    fn deref(&self) -> &Self::Target {
        &self.parent
    }
}

/*

Py_CompileString
PyImport_ExecCodeModuleEx
Py_DECREF
*/

fn make_module(name: &str, code: &str, file: &str) -> Option<NonNull<PyObject>> {
    unsafe {
        let py_err_print = rva_copy::<extern "C" fn()>(0x2ed310);
        let py_compile_string = rva_copy::<
            unsafe extern "C" fn(*const c_char, *const c_char, i32) -> *const PyObject,
        >(0x2ee160);
        let py_import_exec_code_module_ex = rva_copy::<
            unsafe extern "C" fn(*const c_char, *const PyObject, *const c_char) -> *const PyObject,
        >(0x2e3710);
        let c_name = CString::new(name).ok()?;
        let mut code = code.replace('\r', "").trim_end().to_owned();
        code.push('\n');

        let mut code = s2b(&code).ok()?;
        if let Some(pos) = code.iter().position(|&b| b == 0) {
            let line = 1 + code[..pos].iter().filter(|&&b| b == b'\n').count();
            error!("{file:?}: embedded NUL at byte {pos} (line {line})");
            return None;
        }
        code.push(0);
        let file = CString::new(file).ok()?;

        let Some(co) = py_compile_string(code.as_ptr().cast(), file.as_ptr(), 0x101)
            .cast_mut()
            .as_mut()
        else {
            error!("Failed to compile python code");
            rhexdump!(&code);
            py_err_print();
            return None;
        };
        let Some(module) = py_import_exec_code_module_ex(c_name.as_ptr(), co, file.as_ptr())
            .cast_mut()
            .as_mut()
        else {
            error!("Failed to execute python module");
            py_err_print();
            return None;
        };
        co.ob_refcnt -= 1;
        if co.ob_refcnt == 0
            && let Some(destructor) = co.ob_type.as_mut().unwrap().tp_dealloc
        {
            (destructor)(co);
        };
        Some(module.into())
    }
}

fn b2s(b: &[u8]) -> Result<String> {
    WINDOWS_1252
        .decode(b, DecoderTrap::Strict)
        .map_err(|e| anyhow!("Failed to decode: {e}"))
}
fn s2b(s: &str) -> Result<Vec<u8>> {
    WINDOWS_1252
        .encode(s, EncoderTrap::Strict)
        .map_err(|e| anyhow!("Failed to encode: {e}"))
}

fn read_file(path: &str) -> Result<String> {
    unsafe {
        let c_path = CString::new(path)?;
        let mut fh = cFilePack::default();
        (fh.open)(&mut fh, c_path.as_ptr(), 1);
        let size = (fh.get_size)(&mut fh);
        let mut buffer = vec![0u8; usize::try_from(size)? + 1];
        let n_read = (fh.read)(&mut fh, buffer.as_mut_ptr().cast(), buffer.len() - 1);
        (fh.close)(&mut fh);
        buffer.truncate(n_read);
        b2s(&buffer).inspect_err(|e| error!("{e}"))
    }
}
#[sml_hook(0x20cd40, thiscall)]
// #[instrument(ret)]
fn tick(app: *const ()) -> u32 {
    original(app)
}

#[sml_hook(0x18efd0, C)]
fn make_server_entry(ent: &mut ServerEntry) {
    original(ent);
    dbg!(ent);
}

#[repr(C)]
#[derive(Debug, Copy, Clone, Pod, Zeroable, Default)]
pub(crate) struct ServerEntry {
    magic: u16,
    version: u16,
    port: u16,
    max_players: u16,
    num_players: u16,
    flags: u8,
    name: [u8; 32],
    mode: [u8; 16],
    map: [u8; 32],
    _pad: u8,
}

const fn fixed_bytes<const N: usize>(s: &str) -> [u8; N] {
    let src = s.as_bytes();
    assert!(src.len() <= N, "string too long for buffer");
    let mut out = [0u8; N];
    let mut i = 0;
    while i < src.len() {
        out[i] = src[i];
        i += 1;
    }
    out
}

use libc::sockaddr;
// TODO:
// - [x] Create Steam Lobby when hosting game
// - [x] Listen to lobby events
// - [ ] query and show lobbies
// - [ ] handle join request
// - [ ] handle P2P networking stuff™
// - [ ] virtual IPs 240.0.0.0/24

static SERVER_ENTRY: RwLock<ServerEntry> = RwLock::new(unsafe { std::mem::zeroed() });

#[sml_hook(0x20c800, thiscall)]
#[instrument(ret)]
fn load_level(this: *const (), level_path: CStrDisp) {
    use steamworks::{ELobbyType, LobbyCreated_t};
    original(this, level_path);
    let net_flags = this.byte_add(0x30).cast::<u32>().read();
    if net_flags & 2 == 0 {
        return;
    } // bit1 = server; skip SP / client loads
    let mut entry: ServerEntry = std::mem::zeroed();
    let make_entry: unsafe extern "C" fn(*mut ServerEntry) =
        std::mem::transmute(rva::<()>(0x18efd0));
    make_entry(&mut entry);
    let server_entry = &SERVER_ENTRY;
    let mut shared_entry = server_entry.write();
    *shared_entry = entry;
    let st = &*STEAM;
    let call = st.api.SteamAPI_ISteamMatchmaking_CreateLobby(
        st.mm as _,
        ELobbyType::k_ELobbyTypePublic,
        entry.max_players.into(),
    );
    let cb = rust_callback_create(
        size_of::<LobbyCreated_t>() as i32,
        false,
        Some(on_lobby_created),
    );
    if !cb.is_null() {
        st.api.SteamAPI_RegisterCallResult(cb, call);
    }
    return;
}

#[repr(u32)]
#[derive(Debug, Eq, PartialEq)]
enum NetMode {
    None,
    Master,
    Client,
    Browse,
}

extern "C" fn on_lobby_list(param: *mut c_void) {
    let st = &*STEAM;
    let event = unsafe { &*(param as *const LobbyMatchList_t) };
    dbg!(event.m_nLobbiesMatching);
    for i in 0..event.m_nLobbiesMatching {
        let lobby = unsafe {
            st.api
                .SteamAPI_ISteamMatchmaking_GetLobbyByIndex(st.mm, i as i32)
        };
        // TODO: get lobby data, inject server entries, on resolve+connect: return "fake" IP, set up steam P2P
        // st.api.SteamAPI_ISteamMatchmaking_GetLobbyDataByIndex(instancePtr, steamIDLobby, iLobbyData, pchKey, cchKeyBufferSize, pchValue, cchValueBufferSize)
        dbg!(lobby);
    }
}

#[sml_hook(0x18e3c0, C)]
fn init_net_browser(port: u32, host: CStrDisp) -> u32 {
    DID_SERVERS.store(false, std::sync::atomic::Ordering::Relaxed);
    let steam = &*STEAM;
    let call_t = steam
        .api
        .SteamAPI_ISteamMatchmaking_RequestLobbyList(steam.mm);
    let callback = rust_callback_create(
        size_of::<LobbyMatchList_t>() as i32,
        false,
        Some(on_lobby_list),
    );
    steam.api.SteamAPI_RegisterCallResult(callback, call_t);
    original(port, host)
}

static DID_SERVERS: AtomicBool = AtomicBool::new(false);

#[sml_hook(0x18f890, C)]
fn recv_pkt(buffer: *mut u8, size: *mut isize) {
    // let net_mode = rva::<NetMode>(0x466a60).read();
    // if net_mode == NetMode::Browse && !DID_SERVERS.swap(true, std::sync::atomic::Ordering::Relaxed)
    // {
    //     type OnNetBrowseCallback =
    //         unsafe extern "C" fn(addr: *const u8, port: u32, entry: *const ServerEntry, ping: u32);
    //     let on_net_browse_callback: OnNetBrowseCallback = std::mem::transmute(rva::<()>(0x18e460));
    //     const NAME: [u8; 32] = fixed_bytes("[Steam] Test Server :)");
    //     const MODE: [u8; 16] = fixed_bytes("FlagHunt");
    //     const MAP: [u8; 32] = fixed_bytes("FZ");
    //     const ADDR: &[u8] = b"{STEAM_ID}\0";
    //     // create_lobby();
    //     let test = ServerEntry {
    //         magic: 0xceba,
    //         version: 0x101,
    //         port: 0,
    //         max_players: 0x7fff,
    //         num_players: 0x7fff,
    //         flags: 0xff,
    //         name: NAME,
    //         mode: MODE,
    //         map: MAP,
    //         _pad: 0,
    //     };
    //     on_net_browse_callback(ADDR.as_ptr(), test.port as u32, &test, 0);
    // }
    original(buffer, size);
    return;
}

#[sml_hook(0x192f90, C)]
fn preload_library(name: CStrDisp, path: CStrDisp) {
    println!("[PRELOAD] {name} {path}");
    if let Ok(code) = read_file(&path.to_string().replace(".pyc", ".py")) {
        let name = name.to_string();
        let path = path.to_string().replace(".pyc", ".py");
        let res = match crate::lua::patch_file(&name, &path, &code) {
            Ok(new_code) => make_module(&name, &new_code, &path),
            Err(err) => {
                error!("{err}");
                None
            }
        };
        if res.is_some() {
            return;
        }
        warn!("{path} failed to patch!");
    } else {
        warn!("{path} python source not found!");
    }
    return original(name, path);

    // if path.to_string().ends_with(".py") {
    //     let path = path.to_string();
    //     if let Ok(code) = read_file(&path) {
    //         let name = name.to_string();
    //         if make_module(&name, &code, &path).is_none() {
    //             py_err_print();
    //         };

    //         return;
    //     };
    // }

    // let ptr = rva::<*const c_char>(0x44ae6c).cast_const();
    // let p = if !ptr.is_null() {
    //     CStrDisp::from_ptr(ptr.read()).to_string()
    // } else {
    //     Default::default()
    // };
    // println!("Preload {p}{path}");
    // let c_path = CString::new(path.to_string().replace(".pyc", ".py")).unwrap();
    // let mut fh = cFilePack::default();
    // dbg!((fh.open)(&mut fh, c_path.as_ptr(), 1));
    // let size = (fh.get_size)(&mut fh);
    // let mut buffer = vec![0u8; usize::try_from(size).unwrap() + 1];
    // let n_read = (fh.read)(&mut fh, buffer.as_mut_ptr().cast(), buffer.len() - 1);
    // dbg!((fh.close)(&mut fh));
    // let b = &buffer[..n_read + 1];

    // rhexdump!(&b[b.len() - 0x10..]);

    // if let Ok(code) = CStr::from_bytes_until_nul(b)
    //     && let Ok(code) = code.to_str()
    // {
    //     println!(
    //         "{p}{path}: {} chars, {} lines",
    //         code.chars().count(),
    //         code.lines().count()
    //     );
    // }

    // return original(name, path);
}
