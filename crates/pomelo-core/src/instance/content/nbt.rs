//! `servers.dat` 与 `level.dat` 的二进制 NBT 编解码。

use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerEntry {
    pub name: String,
    pub ip: String,
}

pub fn list_servers(game_dir: &Path) -> Vec<ServerEntry> {
    let path = game_dir.join("servers.dat");
    let Ok(file) = fs::File::open(path) else { return Vec::new() };
    let mut dec = flate2::read::GzDecoder::new(file);
    let mut data = Vec::new();
    if dec.read_to_end(&mut data).is_err() {
        return Vec::new();
    }
    servers_from_nbt(&data).unwrap_or_default()
}

pub fn save_servers(game_dir: &Path, servers: &[ServerEntry]) -> std::io::Result<()> {
    let raw = servers_to_nbt(servers);
    let path = game_dir.join("servers.dat");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::File::create(path)?;
    let mut enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    std::io::Write::write_all(&mut enc, &raw)?;
    enc.finish()?;
    Ok(())
}

pub fn servers_to_nbt(servers: &[ServerEntry]) -> Vec<u8> {
    let mut buf = vec![10, 0, 0];
    buf.push(9);
    write_nbt_str(&mut buf, "servers");
    buf.push(10);
    buf.extend_from_slice(&(servers.len() as i32).to_be_bytes());
    for server in servers {
        write_string_tag(&mut buf, "name", &server.name);
        write_string_tag(&mut buf, "ip", &server.ip);
        buf.push(0);
    }
    buf.push(0);
    buf
}

pub fn servers_from_nbt(data: &[u8]) -> Option<Vec<ServerEntry>> {
    if data.first().copied() != Some(10) {
        return None;
    }
    let mut i = 1usize;
    let _ = read_string(data, &mut i)?;
    find_server_list(data, &mut i)
}

fn find_server_list(data: &[u8], i: &mut usize) -> Option<Vec<ServerEntry>> {
    loop {
        if *i >= data.len() {
            return None;
        }
        let tag = data[*i];
        *i += 1;
        if tag == 0 {
            return None;
        }
        let name = read_string(data, i)?;
        if tag == 9 && name == "servers" {
            let elem = *data.get(*i)?;
            *i += 1;
            let n = read_i32(data, i)?;
            if elem != 10 {
                return None;
            }
            let mut out = Vec::new();
            for _ in 0..n {
                out.push(read_server_compound(data, i)?);
            }
            return Some(out);
        }
        if tag == 10 {
            if let Some(found) = find_server_list(data, i) {
                return Some(found);
            }
            continue;
        }
        skip_payload(tag, data, i)?;
    }
}

fn read_server_compound(data: &[u8], i: &mut usize) -> Option<ServerEntry> {
    let mut name = String::new();
    let mut ip = String::new();
    loop {
        let tag = *data.get(*i)?;
        *i += 1;
        if tag == 0 {
            break;
        }
        let key = read_string(data, i)?;
        if tag == 8 {
            let value = read_string(data, i)?;
            if key == "name" {
                name = value;
            } else if key == "ip" {
                ip = value;
            }
        } else if tag == 10 {
            let _ = find_server_list(data, i);
        } else {
            skip_payload(tag, data, i)?;
        }
    }
    if ip.is_empty() {
        None
    } else {
        if name.is_empty() {
            name = ip.clone();
        }
        Some(ServerEntry { name, ip })
    }
}

fn write_nbt_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    buf.extend_from_slice(bytes);
}

fn write_string_tag(buf: &mut Vec<u8>, name: &str, value: &str) {
    buf.push(8);
    write_nbt_str(buf, name);
    write_nbt_str(buf, value);
}

pub fn read_level_name(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut dec = flate2::read::GzDecoder::new(file);
    let mut data = Vec::new();
    dec.read_to_end(&mut data).ok()?;
    level_name_from_nbt(&data)
}

pub fn level_name_from_nbt(data: &[u8]) -> Option<String> {
    if data.first().copied() != Some(10) {
        return None;
    }
    let mut i = 1usize;
    let _ = read_string(data, &mut i)?;
    find_level_name(data, &mut i)
}

fn find_level_name(data: &[u8], i: &mut usize) -> Option<String> {
    loop {
        if *i >= data.len() {
            return None;
        }
        let tag = data[*i];
        *i += 1;
        if tag == 0 {
            return None;
        }
        let name = read_string(data, i)?;
        if tag == 8 && name == "LevelName" {
            return Some(read_string(data, i)?);
        }
        if tag == 10 {
            if let Some(found) = find_level_name(data, i) {
                return Some(found);
            }
            continue;
        }
        skip_payload(tag, data, i)?;
    }
}

fn skip_payload(tag: u8, data: &[u8], i: &mut usize) -> Option<()> {
    match tag {
        1 => *i += 1,
        2 => *i += 2,
        3 | 5 => *i += 4,
        4 | 6 => *i += 8,
        7 => {
            let n = read_i32(data, i)? as usize;
            *i += n;
        }
        8 => {
            let _ = read_string(data, i)?;
        }
        9 => {
            let elem = *data.get(*i)?;
            *i += 1;
            let n = read_i32(data, i)?;
            for _ in 0..n {
                if elem == 0 {
                    break;
                }
                if elem == 10 {
                    find_level_name(data, i);
                } else {
                    skip_payload(elem, data, i)?;
                }
            }
        }
        11 => {
            let n = read_i32(data, i)? as usize;
            *i += n.saturating_mul(4);
        }
        12 => {
            let n = read_i32(data, i)? as usize;
            *i += n.saturating_mul(8);
        }
        _ => return None,
    }
    if *i > data.len() {
        None
    } else {
        Some(())
    }
}

fn read_i32(data: &[u8], i: &mut usize) -> Option<i32> {
    let b = data.get(*i..*i + 4)?;
    *i += 4;
    Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_string(data: &[u8], i: &mut usize) -> Option<String> {
    let b = data.get(*i..*i + 2)?;
    let n = u16::from_be_bytes([b[0], b[1]]) as usize;
    *i += 2;
    let bytes = data.get(*i..*i + n)?;
    *i += n;
    Some(String::from_utf8_lossy(bytes).into_owned())
}
