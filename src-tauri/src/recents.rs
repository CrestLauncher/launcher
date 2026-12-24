//! Records servers joined from inside the game, so they appear under
//! Recent Servers with the name and icon from the game's `servers.dat`.

use crate::state::{self, RecentServer};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};

/// `[..] [Render thread/INFO]: Connecting to host, 25565` -> address.
/// Only the first `]: ` counts, so chat text can't pose as this line.
pub fn connect_address(line: &str) -> Option<String> {
    let message = match line.split_once("<![CDATA[") {
        Some((_, xml)) => xml.split("]]>").next()?,
        None if line.starts_with('[') => line.split_once("]: ")?.1,
        None => return None,
    };
    let (host, port) = message.strip_prefix("Connecting to ")?.split_once(", ")?;
    let port: u16 = port.trim().parse().ok()?;
    let host = host.trim().trim_end_matches('.');
    let valid = !host.is_empty()
        && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c));
    valid.then(|| match port {
        25565 => host.to_string(),
        _ => format!("{host}:{port}"),
    })
}

struct Saved {
    name: String,
    ip: String,
    icon: Option<String>,
}

/// Minimal reader for the uncompressed NBT in `servers.dat`.
struct Nbt<'a>(&'a [u8]);

impl<'a> Nbt<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.0.len() {
            return None;
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Some(head)
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn len(&mut self) -> Option<usize> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?) as usize)
    }
    fn string(&mut self) -> Option<String> {
        let n = u16::from_be_bytes(self.take(2)?.try_into().ok()?);
        Some(String::from_utf8_lossy(self.take(n as usize)?).into_owned())
    }
    fn walk(&mut self, tag: u8, depth: u8, out: &mut Vec<Saved>) -> Option<()> {
        if depth > 8 {
            return None;
        }
        match tag {
            1 => drop(self.take(1)?),
            2 => drop(self.take(2)?),
            3 | 5 => drop(self.take(4)?),
            4 | 6 => drop(self.take(8)?),
            7 | 11 | 12 => {
                let width = match tag { 7 => 1, 11 => 4, _ => 8 };
                let n = self.len()?;
                self.take(n.checked_mul(width)?)?;
            }
            8 => drop(self.string()?),
            9 => {
                let inner = self.byte()?;
                let n = self.len()?;
                if inner == 0 {
                    return Some(());
                }
                for _ in 0..n {
                    self.walk(inner, depth + 1, out)?;
                }
            }
            10 => {
                let (mut name, mut ip, mut icon) = (None, None, None);
                loop {
                    let child = self.byte()?;
                    if child == 0 {
                        break;
                    }
                    let key = self.string()?;
                    match (child, key.as_str()) {
                        (8, "name") => name = Some(self.string()?),
                        (8, "ip") => ip = Some(self.string()?),
                        (8, "icon") => icon = Some(self.string()?),
                        _ => self.walk(child, depth + 1, out)?,
                    }
                }
                if let (Some(name), Some(ip)) = (name, ip) {
                    out.push(Saved { name, ip, icon });
                }
            }
            _ => return None,
        }
        Some(())
    }
}

fn saved_servers(bytes: &[u8]) -> Vec<Saved> {
    let mut out = Vec::new();
    let mut nbt = Nbt(bytes);
    if nbt.byte() == Some(10) && nbt.string().is_some() {
        let _ = nbt.walk(10, 0, &mut out);
    }
    out
}

fn same_address(a: &str, b: &str) -> bool {
    let key = |s: &str| {
        let (host, port) = crate::servers::split_address(s);
        (host.trim_end_matches('.').to_ascii_lowercase(), port)
    };
    key(a) == key(b)
}

async fn store(app: &AppHandle, entry: RecentServer) {
    let mut list = state::State::global().recent_servers.write().await;
    list.retain(|s| !same_address(&s.address, &entry.address));
    list.insert(0, entry);
    list.truncate(10);
    let _ = state::save_recent_servers(app, &list).await;
    let _ = app.emit("recent://updated", list.clone());
}

pub async fn remember(app: AppHandle, game_dir: PathBuf, address: String) {
    let bytes = tokio::fs::read(game_dir.join("servers.dat")).await.unwrap_or_default();
    let saved = saved_servers(&bytes)
        .into_iter()
        .find(|s| same_address(&s.ip, &address));
    let old = state::State::global()
        .recent_servers
        .read()
        .await
        .iter()
        .find(|s| same_address(&s.address, &address))
        .cloned();
    let fallback_name = if address.parse::<std::net::IpAddr>().is_ok() {
        address.clone()
    } else {
        address.split(['.', ':']).next().unwrap_or(&address).to_string()
    };
    let mut entry = RecentServer {
        name: saved
            .as_ref()
            .map(|s| s.name.clone())
            // The game's default label says nothing about the server.
            .filter(|n| n != "Minecraft Server")
            .or_else(|| old.as_ref().map(|o| o.name.clone()))
            .unwrap_or(fallback_name),
        tags: old.as_ref().map(|o| o.tags.clone()).unwrap_or_default(),
        players: String::new(),
        icon: saved
            .and_then(|s| s.icon)
            .map(|b64| format!("data:image/png;base64,{}", b64.replace('\n', "")))
            .or_else(|| old.and_then(|o| o.icon)),
        last_used: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        address: address.clone(),
    };
    store(&app, entry.clone()).await;
    if let Ok(ping) = crate::servers::slp_ping(&address).await {
        if ping.online {
            entry.players = ping.players.unwrap_or_default();
            entry.icon = ping.favicon.or(entry.icon);
            store(&app, entry).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_connect_lines_but_not_chat() {
        let line = "[12:00:00] [Render thread/INFO]: Connecting to abc.aternos.me, 25565";
        assert_eq!(connect_address(line).as_deref(), Some("abc.aternos.me"));
        let chat = "[12:00:00] [Render thread/INFO]: [CHAT] ]: Connecting to evil, 1";
        assert_eq!(connect_address(chat), None);
    }

    #[test]
    fn reads_servers_dat() {
        fn text(out: &mut Vec<u8>, s: &str) {
            out.extend((s.len() as u16).to_be_bytes());
            out.extend(s.as_bytes());
        }
        let mut b = vec![10, 0, 0, 9];
        text(&mut b, "servers");
        b.extend([10, 0, 0, 0, 1]);
        for (k, v) in [("name", "Mine"), ("ip", "abc.aternos.me")] {
            b.push(8);
            text(&mut b, k);
            text(&mut b, v);
        }
        b.extend([0, 0]);
        let list = saved_servers(&b);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Mine");
    }
}
