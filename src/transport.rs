//! Each pipe has one reader. All protocol state belongs to the main event loop.
//! A stalled server must not hold up Winc selection events or shutdown.
use crate::config::Config;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufReader, BufWriter},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
use winc_plugin::wire;

pub enum Event {
    Host(Value),
    Server(u64, Value),
    Disconnected(u64),
    Exit,
}

pub fn read_host(tx: SyncSender<Event>) {
    let mut input = BufReader::new(io::stdin().lock());
    while let Some(v) = wire::read(&mut input) {
        if tx.send(Event::Host(v)).is_err() {
            return;
        }
    }
    let _ = tx.send(Event::Exit);
}

pub fn write_host(msg: &Value) -> bool {
    wire::write(io::stdout().lock(), msg).is_ok()
}

fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

fn discover(cfg: &Config) -> Option<PathBuf> {
    if !cfg.server.is_empty() {
        return Some(cfg.server.clone().into());
    }
    if let Some(p) = env::var_os("WINC_COPILOT_SERVER").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    let exe = env::current_exe().ok()?;
    let dir = exe.parent()?;
    let js = "server/node_modules/@github/copilot-language-server/dist/language-server.js";
    let beside = dir.join(js);
    if beside.is_file() {
        return Some(beside);
    }
    // Local development: find the pinned dependency beside the Cargo target
    // directory, never in the document or project currently open in Winc.
    if let Some(target) = dir
        .ancestors()
        .take(4)
        .find(|p| p.file_name().is_some_and(|n| n == "target"))
        && let Some(root) = target.parent()
        && root.join(js).is_file()
    {
        return Some(root.join(js));
    }
    on_path(if cfg!(windows) {
        "copilot-language-server.exe"
    } else {
        "copilot-language-server"
    })
}

fn launch(cfg: &Config) -> Result<(Command, PathBuf), &'static str> {
    let path = discover(cfg).ok_or("找不到官方语言服务器，请重新安装插件或配置 serverPath")?;
    if !path.is_absolute() || !path.is_file() {
        return Err("服务器路径无效，请选择官方 .exe 或 language-server.js 的绝对路径");
    }
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let mut cmd = if extension == "js" {
        let node = if cfg.node.is_empty() {
            on_path(if cfg!(windows) { "node.exe" } else { "node" })
                .ok_or("找不到 Node.js，请配置 nodePath")?
        } else {
            PathBuf::from(&cfg.node)
        };
        if !node.is_absolute()
            || !node.is_file()
            || (cfg!(windows)
                && !node
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        {
            return Err("Node.js 路径无效，请选择 node.exe 的绝对路径");
        }
        let mut cmd = Command::new(node);
        cmd.arg(&path);
        cmd
    } else if extension == "exe" || (!cfg!(windows) && extension.is_empty()) {
        Command::new(&path)
    } else {
        return Err("请直接指定官方 .exe 或 .js，不支持命令行和脚本包装器");
    };
    cmd.arg("--stdio")
        .current_dir(path.parent().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Use CLS's own device flow and credential management. Do not inspect
    // or forward editor/terminal overrides for personal access tokens.
    for name in [
        "GITHUB_TOKEN",
        "GH_TOKEN",
        "COPILOT_GITHUB_TOKEN",
        "GITHUB_COPILOT_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_ENTERPRISE_TOKEN",
        "NODE_OPTIONS",
        "NODE_PATH",
    ] {
        cmd.env_remove(name);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    Ok((cmd, path))
}

pub struct Server {
    child: Child,
    outbound: SyncSender<Value>,
    ack: Receiver<()>,
    pub path: PathBuf,
}

impl Server {
    pub fn start(
        cfg: &Config,
        generation: u64,
        tx: SyncSender<Event>,
    ) -> Result<Self, &'static str> {
        let (mut cmd, path) = launch(cfg)?;
        let mut child = cmd
            .spawn()
            .map_err(|_| "无法启动官方语言服务器，请检查文件权限与运行环境")?;
        let mut input = BufReader::new(child.stdout.take().unwrap());
        let mut output = BufWriter::new(child.stdin.take().unwrap());
        let (outbound, queue) = mpsc::sync_channel::<Value>(64);
        let (acknowledge, ack) = mpsc::channel();
        let fail = tx.clone();
        thread::spawn(move || {
            while let Ok(v) = queue.recv() {
                if wire::write(&mut output, &v).is_err() {
                    let _ = fail.send(Event::Disconnected(generation));
                    break;
                }
            }
        });
        thread::spawn(move || {
            while let Some(v) = wire::read_limited(&mut input, 8 << 20) {
                if v["id"] == "stop" && v.get("method").is_none() {
                    let _ = acknowledge.send(());
                } else if tx.send(Event::Server(generation, v)).is_err() {
                    return;
                }
            }
            let _ = tx.send(Event::Disconnected(generation));
        });
        Ok(Self {
            child,
            outbound,
            ack,
            path,
        })
    }

    pub fn send(&self, msg: Value) -> bool {
        self.outbound.try_send(msg).is_ok()
    }

    pub fn stop(mut self, initialized: bool) {
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        if initialized
            && self.send(json!({"jsonrpc":"2.0","id":"stop","method":"shutdown","params":null}))
        {
            let _ = self.ack.recv_timeout(Duration::from_millis(750));
        }
        self.send(json!({"jsonrpc":"2.0","method":"exit","params":{}}));
        drop(self.outbound);
        let until = Instant::now() + Duration::from_millis(450);
        while Instant::now() < until {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(15));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
