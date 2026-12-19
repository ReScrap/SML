use std::sync::{Arc, LazyLock, OnceLock};

use sml_types::CStrDisp;
use steamworks::*;

pub(crate) struct SteamClient {
    pub api: SteamApi,
    pub pipe: u32,
    pub client: isize,
    pub mm: isize,
    pub net: isize,
    pub user: isize,
    pub me: u64,
}

unsafe impl Sync for SteamClient {}
unsafe impl Send for SteamClient {}

pub(crate) fn steam_id(id: u64) -> CSteamID {
    unsafe { std::mem::transmute::<u64, CSteamID>(id) }
}

pub(crate) fn steam_id64(id: CSteamID) -> u64 {
    unsafe { std::mem::transmute::<CSteamID, u64>(id) }
}


#[allow(clippy::missing_safety_doc)]
unsafe extern "C" fn msg_hook(severity: std::ffi::c_int, msg: *const std::ffi::c_char) {
    let msg = CStrDisp::from_ptr(msg);
    println!("[STEAM:{severity}]: {msg}");
}


pub(crate) static STEAM: LazyLock<SteamClient> = LazyLock::new(|| unsafe {
    let lib = libloading::os::windows::Library::open_already_loaded("steam_api.dll").unwrap();
    let api = SteamApi::from_library(lib).unwrap();
    let pipe = api.SteamAPI_GetHSteamPipe();
    let client = api.SteamInternal_CreateInterface(c"SteamClient017".as_ptr().cast()) as isize;
    let utils =
        api.SteamAPI_ISteamClient_GetISteamUtils(client, pipe, c"SteamUtils009".as_ptr());
    api.SteamAPI_ISteamUtils_SetWarningMessageHook(utils as _, Some(msg_hook));
    let user = api.SteamAPI_GetHSteamUser();
    let mm = api.SteamAPI_ISteamClient_GetISteamMatchmaking(
        client,
        user,
        pipe,
        c"SteamMatchMaking009".as_ptr(),
    );
    let net = api.SteamAPI_ISteamClient_GetISteamNetworking(
        client,
        user,
        pipe,
        c"SteamNetworking005".as_ptr(),
    );
    let suser =
        api.SteamAPI_ISteamClient_GetISteamUser(client, user, pipe, c"SteamUser021".as_ptr());
    let me = api.SteamAPI_ISteamUser_GetSteamID(suser as _);
    dbg!(api.SteamAPI_ISteamNetworking_AllowP2PPacketRelay(net as _, true));
    SteamClient {
        api,
        pipe,
        client,
        mm: mm.addr() as isize,
        net: net.addr() as isize,
        user: suser.addr() as isize,
        me
    }
});

