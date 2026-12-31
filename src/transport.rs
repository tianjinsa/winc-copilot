//! Each pipe has one reader. All protocol state belongs to the main event loop.
//! A stalled server must not hold up Winc selection events or shutdown.
use crate::config::Config;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufReader, BufWriter},
    path::{Path, PathBuf},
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
    NpmPrefix(Option<PathBuf>),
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

const NODE: &str = if cfg!(windows) { "node.exe" } else { "node" };
const NPM: &str = if cfg!(windows) { "npm.cmd" } else { "npm" };
const ENTRY: &str = "node_modules/@github/copilot-language-server/dist/language-server.js";

fn executable(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    {
        ["exe", "cmd", "bat"]
            .iter()
            .any(|ext| has_extension(path, ext))
    }
}

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|p| executable(p))
}

fn configured(path: &Path) -> PathBuf {
    if let Ok(relative) = path.strip_prefix("~")
        && let Some(home) = env::home_dir()
    {
        return home.join(relative);
    }
    path.to_owned()
}

fn in_bin(dir: &Path) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &[
            "copilot-language-server.exe",
            "copilot-language-server.cmd",
            "copilot-language-server.bat",
        ]
    } else {
        &["copilot-language-server"]
    };
    names
        .iter()
        .map(|name| dir.join(name))
        .find(|p| executable(p))
}

fn in_prefix(prefix: &Path) -> Option<PathBuf> {
    if !prefix.is_absolute() {
        return None;
    }
    let (bin, lib) = if cfg!(windows) {
        (prefix.to_owned(), prefix.to_owned())
    } else {
        (prefix.join("bin"), prefix.join("lib"))
    };
    in_bin(&bin).or_else(|| {
        let js = lib.join(ENTRY);
        js.is_file().then_some(js)
    })
}

fn discover(cfg: &Config, prefix: Option<&Path>) -> Option<PathBuf> {
    if !cfg.server.is_empty() {
        return Some(configured(Path::new(&cfg.server)));
    }
    if let Some(p) = env::var_os("WINC_COPILOT_SERVER").filter(|p| !p.is_empty()) {
        return Some(configured(Path::new(&p)));
    }
    if let Some(path) = env::var_os("PATH")
        && let Some(server) = env::split_paths(&path)
            .filter(|d| d.is_absolute())
            .find_map(|d| in_bin(&d))
    {
        return Some(server);
    }
    ["npm_config_prefix", "NPM_CONFIG_PREFIX"]
        .into_iter()
        .filter_map(env::var_os)
        .find_map(|p| in_prefix(Path::new(&p)))
        .or_else(|| prefix.and_then(in_prefix))
        .or_else(|| {
            #[cfg(windows)]
            {
                in_prefix(&PathBuf::from(env::var_os("APPDATA")?).join("npm"))
            }
            #[cfg(unix)]
            {
                in_prefix(&env::home_dir()?.join(".local"))
            }
        })
}

// Query the user configuration once off the editor thread. Do not inherit a
// workspace cwd or look for an npm executable in the document directory.
pub fn query_prefix(tx: SyncSender<Event>) {
    thread::spawn(move || {
        let _ = tx.send(Event::NpmPrefix(npm_prefix()));
    });
}

fn npm_prefix() -> Option<PathBuf> {
    let mut cmd = Command::new(on_path(NPM)?);
    cmd.args(["prefix", "-g"])
        .current_dir(env::home_dir()?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    sanitize(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let path = PathBuf::from(std::str::from_utf8(&output.stdout).ok()?.trim());
    path.is_absolute().then_some(path)
}

fn resolve_entry(path: PathBuf) -> PathBuf {
    // npm creates a .cmd shim on Windows and a symlink on Unix. Run
    // the JS entry directly, so nodePath and process shutdown work for both.
    if cfg!(windows)
        && (has_extension(&path, "cmd") || has_extension(&path, "bat"))
        && path
            .file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case("copilot-language-server"))
        && let Some(parent) = path.parent()
        && let js = parent.join(ENTRY)
        && js.is_file()
    {
        return js;
    }
    #[cfg(unix)]
    if path.is_symlink()
        && let Ok(target) = path.canonicalize()
        && javascript(&target)
    {
        return target;
    }
    path
}

fn javascript(path: &Path) -> bool {
    ["js", "cjs", "mjs"]
        .iter()
        .any(|ext| has_extension(path, ext))
}

fn launch(cfg: &Config, prefix: Option<&Path>) -> Result<(Command, PathBuf), &'static str> {
    let Some(path) = discover(cfg, prefix) else {
        return Err(if on_path(NPM).is_none() || on_path(NODE).is_none() {
            "未找到 CLS。请安装 Node.js LTS 和 npm 并加入 PATH，然后在插件「需要的程序」中安装，或通过 serverPath 指定独立程序"
        } else {
            "未找到 CLS，请打开设置 → 插件 → Copilot Suggestions → 需要的程序 → 安装，或配置 serverPath"
        });
    };
    if !path.is_absolute() || !path.is_file() {
        return Err("服务器路径无效，请在 serverPath 中选择官方 CLS 的绝对路径");
    }
    let path = resolve_entry(path);
    let mut cmd = if javascript(&path) {
        let node = if cfg.node.is_empty() {
            on_path(NODE)
                .or_else(|| {
                    let node = path.ancestors().nth(5)?.join(NODE);
                    (cfg!(windows) && executable(&node)).then_some(node)
                })
                .ok_or("找不到 Node.js，请安装 Node.js LTS 并加入 PATH 或配置 nodePath")?
        } else {
            configured(Path::new(&cfg.node))
        };
        if !executable(&node) || (cfg!(windows) && !has_extension(&node, "exe")) {
            return Err("Node.js 路径无效，请选择可执行的 node 或 node.exe 的绝对路径");
        }
        let mut cmd = Command::new(node);
        cmd.arg(&path);
        cmd
    } else if executable(&path) {
        Command::new(&path)
    } else {
        return Err("CLS 不可执行，请检查 serverPath 和文件执行权限");
    };
    cmd.arg("--stdio")
        .current_dir(path.parent().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    sanitize(&mut cmd);
    Ok((cmd, path))
}

fn sanitize(cmd: &mut Command) {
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
        prefix: Option<&Path>,
        generation: u64,
        tx: SyncSender<Event>,
    ) -> Result<Self, &'static str> {
        let (mut cmd, path) = launch(cfg, prefix)?;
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
