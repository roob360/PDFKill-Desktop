//! Kendali dari luar: server kecil di `127.0.0.1` (hanya bila jendela dibuka dengan
//! `--kendali`), klien CLI (`--perintah`), dan jembatan MCP lewat stdio (`--mcp`).
//!
//! Protokol: satu baris JSON per permintaan `{token, id, params}` dan satu baris balasan
//! `{ok, result}` atau `{ok, error}`. Token acak ditulis ke berkas di folder pengguna.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Map, Value, json};

use crate::commands::COMMANDS;

/// Batas satu baris permintaan.
const LIMIT: u64 = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(30);

/// Permintaan yang menunggu dikerjakan utas antarmuka.
pub struct Call {
    pub id: String,
    pub params: Value,
    /// Lewat dari ini pemanggil sudah menyerah; jangan dikerjakan.
    pub deadline: Instant,
    pub reply: Sender<Result<Value, String>>,
}

/// `%LOCALAPPDATA%\PDFKill-Rust\kendali.json`, atau `PDFKILL_KENDALI`.
pub fn info_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("PDFKILL_KENDALI") {
        return Ok(path.into());
    }
    let base = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA tidak ada")?;
    Ok(Path::new(&base).join("PDFKill-Rust").join("kendali.json"))
}

/// 256 bit dari benih acak sistem operasi.
fn new_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("sumber acak sistem operasi tidak tersedia");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Batas koneksi serentak; satu koneksi menahan satu thread sampai habis waktu.
const MAX_CONNECTIONS: usize = 16;
static OPEN: AtomicUsize = AtomicUsize::new(0);

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub struct Server {
    pub port: u16,
    pub calls: Receiver<Call>,
    info: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.info);
    }
}

/// Mulai mendengarkan; `port` 0 memilih sendiri.
pub fn serve(port: u16, ctx: egui::Context, info: PathBuf) -> Result<Server, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = new_token();
    if let Some(folder) = info.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let written = json!({ "port": port, "token": token, "pid": std::process::id() });
    std::fs::write(&info, written.to_string()).map_err(|e| e.to_string())?;

    let (sender, calls) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if OPEN.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                OPEN.fetch_sub(1, Ordering::AcqRel);
                continue;
            }
            let (sender, ctx, token) = (sender.clone(), ctx.clone(), token.clone());
            std::thread::spawn(move || {
                connection(stream, &sender, &ctx, &token);
                OPEN.fetch_sub(1, Ordering::AcqRel);
            });
        }
    });
    Ok(Server { port, calls, info })
}

fn connection(stream: TcpStream, sender: &Sender<Call>, ctx: &egui::Context, token: &str) {
    let _ = stream.set_read_timeout(Some(TIMEOUT));
    let Ok(mut output) = stream.try_clone() else {
        return;
    };
    let mut input = BufReader::new(stream);
    loop {
        let mut line = String::new();
        match (&mut input).take(LIMIT).read_line(&mut line) {
            Ok(n) if n > 0 && line.ends_with('\n') => {}
            _ => return,
        }
        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        // Tanpa token yang benar: putus, tanpa menjelaskan apa pun.
        if !request["token"].as_str().is_some_and(|t| same(t, token)) {
            return;
        }
        let (reply, result) = mpsc::channel();
        let call = Call {
            id: request["id"].as_str().unwrap_or_default().to_owned(),
            params: request["params"].clone(),
            deadline: Instant::now() + TIMEOUT,
            reply,
        };
        if sender.send(call).is_err() {
            return;
        }
        ctx.request_repaint();
        let answer = match result.recv_timeout(TIMEOUT) {
            Ok(Ok(result)) => json!({ "ok": true, "result": result }),
            Ok(Err(error)) => json!({ "ok": false, "error": error }),
            Err(_) => json!({ "ok": false, "error": "Aplikasi tidak menjawab" }),
        };
        if writeln!(output, "{answer}").is_err() {
            return;
        }
    }
}

/// Kirim satu perintah ke aplikasi yang sedang terbuka.
pub fn call(info: &Path, id: &str, params: &Value) -> Result<Value, String> {
    let missing = "Tidak ada aplikasi yang menerima kendali; jalankan pdfkill --kendali 0";
    let text = std::fs::read_to_string(info).map_err(|_| missing)?;
    let saved: Value = serde_json::from_str(&text).map_err(|_| missing)?;
    let port = saved["port"].as_u64().and_then(|p| u16::try_from(p).ok());
    let mut stream =
        TcpStream::connect((Ipv4Addr::LOCALHOST, port.ok_or(missing)?)).map_err(|_| missing)?;
    let _ = stream.set_read_timeout(Some(TIMEOUT + Duration::from_secs(5)));
    let request = json!({ "token": saved["token"], "id": id, "params": params });
    writeln!(stream, "{request}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let answer: Value = serde_json::from_str(&line).map_err(|_| "Balasan tidak terbaca")?;
    if answer["ok"] == true {
        Ok(answer["result"].clone())
    } else {
        Err(answer["error"]
            .as_str()
            .unwrap_or("Perintah gagal")
            .to_owned())
    }
}

/// Argumen `kunci=nilai` atau satu objek JSON. Nilai yang bukan JSON dianggap teks.
fn parse_params(args: &[String]) -> Result<Value, String> {
    if let [one] = args
        && one.trim_start().starts_with('{')
    {
        return serde_json::from_str(one).map_err(|e| format!("JSON tidak sah: {e}"));
    }
    let mut params = Map::new();
    for arg in args {
        let (key, value) = arg
            .split_once('=')
            .ok_or_else(|| format!("Parameter harus kunci=nilai: {arg}"))?;
        let value = serde_json::from_str(value).unwrap_or_else(|_| Value::from(value));
        params.insert(key.to_owned(), value);
    }
    Ok(Value::Object(params))
}

fn command_list() -> String {
    let mut text = String::new();
    for command in COMMANDS {
        let params: Vec<String> = command
            .params
            .iter()
            .map(|&(name, _, required, _)| {
                if required {
                    format!("{name}=")
                } else {
                    format!("[{name}=]")
                }
            })
            .collect();
        text += &format!(
            "{} {}\n    {}\n",
            command.id,
            params.join(" "),
            command.help
        );
    }
    text
}

/// `pdfkill --perintah <id> [kunci=nilai ...]`.
pub fn run_command(args: &[String]) -> Result<(), String> {
    match args {
        [] => {
            print!("{}", command_list());
            Ok(())
        }
        [id, ..] if id == "daftar" => {
            print!("{}", command_list());
            Ok(())
        }
        [id, file, rest @ ..] if id == "skrip" => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            crate::skrip::run_remote(&text, rest.iter().any(|a| a == "--lanjut"))
        }
        [id, rest @ ..] => {
            let result = call(&info_path()?, id, &parse_params(rest)?)?;
            println!("{result:#}");
            Ok(())
        }
    }
}

fn tool_name(id: &str) -> String {
    id.replace('.', "_")
}

/// `compact`: tanpa keterangan per parameter, agar daftar alat lebih hemat token.
fn tools(compact: bool) -> Value {
    let tools: Vec<Value> = COMMANDS
        .iter()
        .map(|command| {
            let properties: Map<String, Value> = command
                .params
                .iter()
                .map(|&(name, kind, _, help)| {
                    let schema = if compact {
                        json!({ "type": kind })
                    } else {
                        json!({ "type": kind, "description": help })
                    };
                    (name.to_owned(), schema)
                })
                .collect();
            let required: Vec<&str> = command.params.iter().filter(|p| p.2).map(|p| p.0).collect();
            json!({
                "name": tool_name(command.id),
                "description": command.help,
                "inputSchema": { "type": "object", "properties": properties, "required": required },
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Jawab satu pesan JSON-RPC; `None` untuk pemberitahuan.
fn mcp_reply(
    message: &Value,
    run: &dyn Fn(&str, &Value) -> Result<Value, String>,
    compact: bool,
) -> Option<Value> {
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "pdfkill", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Mengendalikan jendela PDFKill yang sedang terbuka. Halaman mulai 1, \
                             koordinat satuan PDF dari kiri atas. Simpan hanya bila diminta.",
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools(compact)),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let outcome = match COMMANDS.iter().find(|c| tool_name(c.id) == name) {
                Some(command) => run(command.id, &params["arguments"]),
                None => Err(format!("Alat tidak dikenal: {name}")),
            };
            let (text, failed) = match outcome {
                Ok(value) => (value.to_string(), false),
                Err(error) => (error, true),
            };
            Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": failed }))
        }
        method => Err(json!({ "code": -32601, "message": format!("Tidak dikenal: {method}") })),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    })
}

/// `pdfkill --mcp`: server MCP lewat stdio yang meneruskan ke aplikasi yang terbuka.
pub fn run_mcp(args: &[String]) -> Result<(), String> {
    let compact = args.iter().any(|a| a == "--compact");
    let args: Vec<String> = args.iter().filter(|a| *a != "--compact").cloned().collect();
    let roots = crate::confine::Roots::parse(&args)?;
    let info = info_path()?;
    let run = |id: &str, params: &Value| {
        roots.check(id, params)?;
        call(&info, id, params)
    };
    let mut output = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(reply) = mcp_reply(&message, &run, compact) {
            writeln!(output, "{reply}").map_err(|e| e.to_string())?;
            output.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_needs_token_and_relays_calls() {
        let info = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-kendali.json");
        let server = serve(0, egui::Context::default(), info.clone()).unwrap();
        let ui = std::thread::spawn(move || {
            for _ in 0..2 {
                let call = server.calls.recv_timeout(TIMEOUT).unwrap();
                let answer = match call.id.as_str() {
                    "app.state" => Ok(call.params),
                    other => Err(format!("tidak: {other}")),
                };
                call.reply.send(answer).unwrap();
            }
            server
        });
        let params = json!({ "page": 2 });
        assert_eq!(call(&info, "app.state", &params).unwrap(), params);
        assert_eq!(call(&info, "x", &params).unwrap_err(), "tidak: x");
        let server = ui.join().unwrap();

        // Token salah: sambungan diputus tanpa balasan dan tidak sampai ke antarmuka.
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port)).unwrap();
        writeln!(stream, r#"{{"token":"salah","id":"app.state"}}"#).unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        assert!(answer.is_empty() && server.calls.try_recv().is_err());

        drop(server);
        assert!(!info.exists());
    }

    #[test]
    fn params_and_mcp() {
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        assert_eq!(
            parse_params(&args(&["page=2", "path=C:/a b.pkp", "ids=[1,2]"])).unwrap(),
            json!({ "page": 2, "path": "C:/a b.pkp", "ids": [1, 2] })
        );
        assert_eq!(
            parse_params(&args(&[r#"{"a":1}"#])).unwrap(),
            json!({ "a": 1 })
        );
        assert!(parse_params(&args(&["tanpa"])).is_err());

        let run = |id: &str, _: &Value| Ok(json!({ "ran": id }));
        let ask = |method: &str, params: Value| {
            mcp_reply(
                &json!({ "id": 1, "method": method, "params": params }),
                &run,
                false,
            )
            .unwrap()
        };
        assert!(ask("initialize", json!({}))["result"]["serverInfo"].is_object());
        let list = ask("tools/list", json!({}));
        assert_eq!(
            list["result"]["tools"].as_array().unwrap().len(),
            COMMANDS.len()
        );
        // Ringkas: skema tanpa keterangan per parameter.
        let plain = serde_json::to_string(&tools(false)).unwrap().len();
        assert!(serde_json::to_string(&tools(true)).unwrap().len() < plain);
        let done = ask("tools/call", json!({ "name": "progress_set_date" }));
        assert_eq!(
            done["result"]["content"][0]["text"],
            r#"{"ran":"progress.set_date"}"#
        );
        assert_eq!(
            ask("tools/call", json!({ "name": "x" }))["result"]["isError"],
            true
        );
        assert_eq!(ask("lain", json!({}))["error"]["code"], -32601);
        assert!(
            mcp_reply(
                &json!({ "method": "notifications/initialized" }),
                &run,
                false
            )
            .is_none()
        );
    }
}
