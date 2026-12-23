//! Accounts: list/select/delete, offline accounts, and the Microsoft
//! device-code login flow (login.live.com -> xboxlive -> xsts -> Mojang
//! profile with the Minecraft launchermeta chain).

use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::launch::offline_uuid;
use crate::state::{self, Account};
use serde::Serialize;
use serde_json::json;
use tauri::AppHandle;

pub const MS_CLIENT_ID: &str = "50428111-eb17-46d5-8493-563f60ef8185"; // placeholder; user must supply their Azure app id
/// "Authenticated" is what sign-in saves; "Microsoft" is accepted too.
pub fn is_microsoft(a: &Account) -> bool {
    a.kind == "Authenticated" || a.kind == "Microsoft"
}

pub const MS_DEVICE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";

/// What the UI renders for an account row.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub created: String,
    pub used: String,
    pub uuid: String,
    pub has_skin: bool,
    pub skin_url: Option<String>,
    pub skin_source_uuid: Option<String>,
    pub skin_preview_url: Option<String>,
}

fn view_of(a: &Account) -> AccountView {
    AccountView {
        id: a.id,
        name: a.name.clone(),
        kind: a.kind.clone(),
        created: a.created.clone(),
        used: a.used.clone(),
        uuid: a.uuid.clone(),
        has_skin: a.skin_url.is_some(),
        skin_url: a.skin_url.clone(),
        skin_source_uuid: a.skin_source_uuid.clone(),
        skin_preview_url: a.skin_preview_url.clone(),
    }
}

#[tauri::command]
pub async fn list_accounts(_app: AppHandle) -> Result<Vec<AccountView>, String> {
    let state = state::State::global();
    let list = state.accounts.read().await;
    Ok(list.iter().map(view_of).collect())
}

/// Add an offline account with the standard offline UUID.
#[tauri::command]
pub async fn add_offline(app: AppHandle, name: String) -> Result<AccountView, String> {
    let n = name.trim();
    if !regex::Regex::new(r"^[A-Za-z0-9_]{3,16}$").unwrap().is_match(n) {
        return Err("Use 3 to 16 letters, numbers or underscores.".into());
    }
    let state = state::State::global();
    let mut list = state.accounts.write().await;
    if list.iter().any(|a| a.name.eq_ignore_ascii_case(n)) {
        return Err("That username is already in the list.".into());
    }
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let id = list.iter().map(|a| a.id).max().unwrap_or(0) + 1;
    let acct = Account {
        id,
        uuid: offline_uuid(n),
        name: n.to_string(),
        kind: "Offline".into(),
        skin_url: None,
        skin_source_uuid: None,
        skin_preview_url: None,
        created: now.clone(),
        used: now.clone(),
        ms_access_token: None,
        ms_refresh_token: None,
        ms_expires_at: None,
    };
    list.insert(0, acct.clone());
    state::save_accounts(&app, &list).await?;
    events::log(&app, ConsoleLineKind::Ok, &format!("[Accounts] Added offline account {n}"));
    Ok(view_of(&acct))
}

/// Rename an offline account. The offline UUID is derived from the
/// exact username string, so renaming also recomputes it — the new
/// name (including its casing) is the identity the game joins with.
/// Microsoft accounts cannot be renamed: their name must stay the
/// canonical Minecraft profile name or premium servers reject the
/// login (exact-case check on their side).
#[tauri::command]
pub async fn rename_account(app: AppHandle, id: u32, name: String) -> Result<AccountView, String> {
    let n = name.trim();
    if !regex::Regex::new(r"^[A-Za-z0-9_]{3,16}$").unwrap().is_match(n) {
        return Err("Use 3 to 16 letters, numbers or underscores.".into());
    }
    let state = state::State::global();
    let mut list = state.accounts.write().await;
    if list.iter().any(|a| a.id != id && a.name.eq_ignore_ascii_case(n)) {
        return Err("That username is already in the list.".into());
    }
    let acct = list
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or("Account not found")?;
    if acct.kind != "Offline" {
        return Err("Microsoft account names come from your Minecraft profile and can't be edited.".into());
    }
    let old = acct.name.clone();
    acct.name = n.to_string();
    acct.uuid = offline_uuid(n);
    let view = view_of(acct);
    state::save_accounts(&app, &list).await?;
    events::log(
        &app,
        ConsoleLineKind::Ok,
        &format!("[Accounts] Renamed offline account {old} -> {n}"),
    );
    Ok(view)
}

/// Delete an account (two-step confirm happens in the UI).
#[tauri::command]
pub async fn delete_account(app: AppHandle, id: u32) -> Result<bool, String> {
    let state = state::State::global();
    let mut list = state.accounts.write().await;
    let removed_uuid = list.iter().find(|a| a.id == id).map(|a| a.uuid.clone());
    let before = list.len();
    list.retain(|a| a.id != id);
    if list.len() == before {
        return Ok(false);
    }
    if let Some(uuid) = removed_uuid {
        crate::tokens::delete_tokens(&app, &uuid);
    }
    state::save_accounts(&app, &list).await?;
    Ok(true)
}

/// Select (make active) an account.
#[tauri::command]
pub async fn select_account(app: AppHandle, id: u32) -> Result<bool, String> {
    let state = state::State::global();
    let mut list = state.accounts.write().await;
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    // The selected account is kept at the front of the list; launch uses it.
    let found = match list.iter().position(|a| a.id == id) {
        Some(i) => {
            let mut a = list.remove(i);
            a.used = now;
            list.insert(0, a);
            state::save_accounts(&app, &list).await?;
            true
        }
        None => false,
    };
    Ok(found)
}

/// Start a Microsoft device-code login. Returns the user_code and
/// verification URL to show; the UI then polls `poll_microsoft`.
#[tauri::command]
pub async fn begin_microsoft(_app: AppHandle) -> Result<serde_json::Value, String> {
    if MS_CLIENT_ID.starts_with("00000000-0000-0000-0000-000000000000") {
        return Err("Microsoft sign-in is not configured: set MS_CLIENT_ID (an Azure application client id) in src-tauri/src/accounts.rs.".into());
    }
    let form = [
        ("client_id", MS_CLIENT_ID),
        ("scope", "XboxLive.signin offline_access"),
    ];
    let v = http::post_form(MS_DEVICE_URL, &form).await?;
    let device_code = v["device_code"].as_str().ok_or("no device_code")?.to_string();
    let user_code = v["user_code"].as_str().ok_or("no user_code")?.to_string();
    let uri = v["verification_uri"].as_str().ok_or("no verification_uri")?.to_string();
    let interval = v["interval"].as_u64().unwrap_or(5);
    let expires = v["expires_in"].as_u64().unwrap_or(900) as i64;

    let handle = uuid::Uuid::new_v4().to_string();
    let state = state::State::global();
    state.ms_logins.write().await.insert(
        handle.clone(),
        state::MsLogin {
            device_code,
            interval,
            expires_at: chrono::Utc::now().timestamp() + expires,
            user_code: user_code.clone(),
            verification_uri: uri.clone(),
            status: "pending".into(),
            error: None,
            account: None,
        },
    );
    Ok(json!({
        "handle": handle,
        "userCode": user_code,
        "verificationUri": uri,
    }))
}

/// One poll step. The UI calls this every `interval` seconds until the
/// returned status is "done" or "error".
#[tauri::command]
pub async fn poll_microsoft(app: AppHandle, handle: String) -> Result<serde_json::Value, String> {
    let state = state::State::global();
    // Snapshot the login under a short lock.
    let snapshot = {
        let logins = state.ms_logins.read().await;
        let l = logins.get(&handle).ok_or("unknown login handle")?;
        l.clone()
    };
    if snapshot.status == "done" {
        return Ok(json!({ "status": "done", "account": view_of(snapshot.account.as_ref().expect("done implies account")) }));
    }
    if chrono::Utc::now().timestamp() > snapshot.expires_at {
        let mut logins = state.ms_logins.write().await;
        if let Some(l) = logins.get_mut(&handle) {
            l.status = "error".into();
            l.error = Some("Code expired".into());
        }
        return Ok(json!({ "status": "error", "error": "Code expired" }));
    }

    // Exchange device code for tokens.
    let token_url = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
    let form = [
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("client_id", MS_CLIENT_ID),
        ("device_code", snapshot.device_code.as_str()),
    ];
    let v = http::post_form(token_url, &form).await?;
    if v.get("error").is_some() {
        let err = v["error"].as_str().unwrap_or("unknown").to_string();
        if err == "authorization_pending" {
            return Ok(json!({ "status": "pending", "userCode": snapshot.user_code }));
        }
        let mut logins = state.ms_logins.write().await;
        if let Some(l) = logins.get_mut(&handle) {
            l.status = "error".into();
            l.error = Some(err.clone());
        }
        return Ok(json!({ "status": "error", "error": err }));
    }
    let ms_token = v["access_token"].as_str().unwrap_or_default().to_string();
    let refresh = v["refresh_token"].as_str().unwrap_or_default().to_string();
    let (mc_token, profile, mc_expires_in) = match minecraft_login(&ms_token).await {
        Ok(r) => r,
        Err(e) => {
            if let Some(l) = state.ms_logins.write().await.get_mut(&handle) {
                l.status = "error".into();
                l.error = Some(e.clone());
            }
            return Ok(json!({ "status": "error", "error": e }));
        }
    };

    let name = profile["name"].as_str().unwrap_or("Player").to_string();
    let mc_uuid = profile["id"].as_str().unwrap_or_default().to_string();
    let skin = profile["skins"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["state"] == "ACTIVE"))
        .and_then(|s| s["url"].as_str().map(str::to_string));

    crate::tokens::store_tokens(&app, &mc_uuid, Some(&mc_token), Some(&refresh))?;
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let state = state::State::global();
    let mut accounts = state.accounts.write().await;
    let id = accounts.iter().map(|a| a.id).max().unwrap_or(0) + 1;
    let acct = Account {
        id,
        uuid: mc_uuid,
        name,
        kind: "Authenticated".into(),
        skin_url: skin,
        skin_source_uuid: None,
        skin_preview_url: None,
        created: now.clone(),
        used: now,
        ms_access_token: None,
        ms_refresh_token: None,
        ms_expires_at: Some(chrono::Utc::now().timestamp() + mc_expires_in),
    };
    let view = view_of(&acct);
    // account.html shows newest first (unshift).
    accounts.insert(0, acct);
    state::save_accounts(&app, &accounts).await?;

    let mut logins = state.ms_logins.write().await;
    if let Some(l) = logins.get_mut(&handle) {
        l.status = "done".into();
        l.account = accounts.iter().find(|a| a.id == id).cloned();
    }
    events::log(&app, ConsoleLineKind::Ok, &format!("[Accounts] Microsoft sign-in complete: welcome {}!", view.name));
    Ok(json!({ "status": "done", "account": view }))
}

/// Microsoft token -> Xbox Live -> XSTS -> Minecraft token and
/// profile. Returns (mc_token, profile, mc_expires_in seconds).
async fn minecraft_login(ms_token: &str) -> Result<(String, serde_json::Value, i64), String> {
    // Xbox Live: user token
    let xbl = http::post_json(
        "https://user.auth.xboxlive.com/user/auth",
        &json!({
            "Properties": { "AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_token}") },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }),
    )
    .await?;
    let xbl_token = xbl["Token"].as_str().unwrap_or_default().to_string();

    // XSTS
    let xsts = http::post_json(
        "https://xsts.auth.xboxlive.com/xsts/authorize",
        &json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }),
    )
    .await?;
    let xsts_token = xsts["Token"].as_str().unwrap_or_default().to_string();
    let uhs = xsts["DisplayClaims"]["xui"][0]["uhs"].as_str().unwrap_or_default().to_string();

    // Minecraft loginermeta
    let mc = http::post_json(
        "https://api.minecraftservices.com/authentication/login_with_xbox",
        &json!({ "identityToken": format!("XBL3.0 x={uhs};{xsts_token}") }),
    )
    .await?;
    let mc_token = mc["access_token"].as_str().unwrap_or_default().to_string();
    let mc_expires_in = mc["expires_in"].as_i64().unwrap_or(86400);

    // Profile (fails if the account does not own Minecraft)
    let profile_url = "https://api.minecraftservices.com/minecraft/profile";
    let profile = http::get_json_auth(profile_url, &mc_token).await?;
    if profile["id"].as_str().map_or(true, str::is_empty) {
        return Err("This account has no Minecraft: Java Edition profile.".into());
    }
    Ok((mc_token, profile, mc_expires_in))
}

/// Exchange a stored Microsoft refresh token for a fresh Minecraft
/// token. Returns (mc_token, refresh_token_to_store, mc_expires_in).
pub async fn refresh_minecraft_token(
    refresh_token: &str,
) -> Result<(String, String, i64), String> {
    let token_url = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", MS_CLIENT_ID),
        ("refresh_token", refresh_token),
        ("scope", "XboxLive.signin offline_access"),
    ];
    // post_form already errors on non-2xx (with the response body),
    // so OAuth error JSON never reaches a success value here.
    let v = http::post_form(token_url, &form).await?;
    let ms_token = v["access_token"].as_str().unwrap_or_default();
    if ms_token.is_empty() {
        return Err("token refresh failed: empty access_token".into());
    }
    let new_refresh = v["refresh_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(refresh_token)
        .to_string();
    let (mc_token, _, mc_expires_in) = minecraft_login(ms_token).await?;
    Ok((mc_token, new_refresh, mc_expires_in))
}

/// Abort a pending login.
#[tauri::command]
pub async fn cancel_microsoft(_app: AppHandle, handle: String) -> Result<bool, String> {
    let state = state::State::global();
    let mut logins = state.ms_logins.write().await;
    Ok(logins.remove(&handle).is_some())
}

/// The avatar image bytes (skin PNG) for an account, as a data URL.
#[tauri::command]
pub async fn skin_face(_app: AppHandle, name: String) -> Result<String, String> {
    let (_, skin) = crate::skins::lookup_profile(&name).await?;
    match skin {
        Some(url) => {
            let bytes = http::get_bytes(&url).await?;
            let b64 = b64_encode(&bytes);
            Ok(format!("data:image/png;base64,{b64}"))
        }
        None => Ok(String::new()),
    }
}

/// Raw skin PNG as a data URL. The webview cannot use a cross-origin
/// image as a WebGL texture without CORS headers, so fetch it here.
#[tauri::command]
pub async fn skin_texture(url: String) -> Result<String, String> {
    const ALLOWED: [&str; 2] = ["https://skinmc.net/", "https://textures.minecraft.net/"];
    // Mojang profile texture URLs are issued over plain http; the
    // same paths are served over https, so upgrade before fetching.
    let url = url
        .strip_prefix("http://textures.minecraft.net/")
        .map(|rest| format!("https://textures.minecraft.net/{rest}"))
        .unwrap_or(url);
    if !ALLOWED.iter().any(|p| url.starts_with(p)) {
        return Err("Unsupported skin host".into());
    }
    // Per-hop host re-validation (redirects included) + a size cap.
    let bytes = http::get_bytes_validated(&url, &ALLOWED, 1_000_000).await?;
    if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("Skin is not a PNG".into());
    }
    Ok(format!("data:image/png;base64,{}", b64_encode(&bytes)))
}

/// Standard base64 encode (with padding).
pub fn b64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(TABLE[(n >> 6) as usize & 63] as char);
        out.push(TABLE[n as usize & 63] as char);
        i += 3;
    }
    let rem = data.len() - i;
    if rem == 1 {
        let n = (data[i] as u32) << 16;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(TABLE[(n >> 6) as usize & 63] as char);
        out.push('=');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::b64_encode;
    use crate::skins::base64_decode;

    #[test]
    fn b64_roundtrip() {
        for s in ["", "a", "ab", "abc", "hello world", "\u{fffd} weird"] {
            let e = b64_encode(s.as_bytes());
            let d = base64_decode(&e).unwrap();
            assert_eq!(d, s.as_bytes(), "roundtrip failed for {s:?}");
        }
    }

    #[test]
    fn b64_known() {
        assert_eq!(b64_encode(b"abc"), "YWJj");
        assert_eq!(b64_encode(b"a"), "YQ==");
        assert_eq!(b64_encode(b"ab"), "YWI=");
    }
}
