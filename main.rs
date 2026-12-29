#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};
use wry::{
    dpi::{LogicalPosition as WebPosition, LogicalSize as WebSize, Rect},
    http::Request,
    WebContext, WebView, WebViewBuilder,
};

const SIDEBAR_WIDTH: f64 = 258.0;
const CLAUDE_URL: &str = "https://claude.ai/";

#[derive(Clone, Serialize, Deserialize)]
struct Account {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Config {
    accounts: Vec<Account>,
    active_id: Option<String>,
}

#[derive(Debug)]
enum UserEvent {
    Switch(String),
    Add(String),
    Rename(String, String),
    Remove(String),
}

struct App {
    window: Option<Window>,
    shell: Option<WebView>,
    claude: Option<WebView>,
    active_context: Option<WebContext>,
    config: Config,
    config_path: PathBuf,
    profiles_dir: PathBuf,
    proxy: EventLoopProxy<UserEvent>,
    active_id: Option<String>,
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Result<Self, Box<dyn Error>> {
        let base = dirs::data_local_dir()
            .ok_or("Could not locate the Windows local app-data directory")?
            .join("ClaudeSwitcher");
        fs::create_dir_all(&base)?;
        let profiles_dir = base.join("profiles");
        fs::create_dir_all(&profiles_dir)?;
        let config_path = base.join("accounts.json");

        let mut config: Config = if config_path.exists() {
            serde_json::from_slice(&fs::read(&config_path)?)?
        } else {
            Config::default()
        };

        if config.accounts.is_empty() {
            config.accounts.push(Account {
                id: uuid::Uuid::new_v4().to_string(),
                name: "Personal".to_string(),
            });
            config.active_id = Some(config.accounts[0].id.clone());
        }
        if config.active_id.as_ref().map(|id| !config.accounts.iter().any(|a| &a.id == id)).unwrap_or(true) {
            config.active_id = config.accounts.first().map(|a| a.id.clone());
        }

        let active_id = config.active_id.clone();
        let mut app = Self {
            window: None,
            shell: None,
            claude: None,
            active_context: None,
            config,
            config_path,
            profiles_dir,
            proxy,
            active_id: None,
        };
        app.save_config()?;
        app.active_id = active_id;
        Ok(app)
    }

    fn save_config(&self) -> Result<(), Box<dyn Error>> {
        let bytes = serde_json::to_vec_pretty(&self.config)?;
        fs::write(&self.config_path, bytes)?;
        Ok(())
    }

    fn profile_path(&self, id: &str) -> PathBuf {
        self.profiles_dir.join(id)
    }

    fn switch_to(&mut self, id: &str) -> Result<(), Box<dyn Error>> {
        if !self.config.accounts.iter().any(|a| a.id == id) {
            return Ok(());
        }
        // Destroy the old WebView before its WebContext. The on-disk profile remains.
        self.claude = None;
        self.active_context = None;

        let path = self.profile_path(id);
        fs::create_dir_all(&path)?;
        let mut context = WebContext::new(Some(path));
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(CLAUDE_URL)
            .with_bounds(content_bounds())
            .with_focused(true);

        let webview = builder.build_as_child(self.window.as_ref().ok_or("Window not ready")?)?;
        self.active_context = Some(context);
        self.claude = Some(webview);
        self.active_id = Some(id.to_string());
        self.config.active_id = Some(id.to_string());
        self.save_config()?;
        self.refresh_shell()?;
        Ok(())
    }

    fn refresh_shell(&self) -> Result<(), Box<dyn Error>> {
        if let Some(shell) = &self.shell {
            shell.evaluate_script(&format!(
                "window.renderAccounts({}, {});",
                serde_json::to_string(&self.config.accounts)?,
                serde_json::to_string(&self.active_id)?
            ))?;
        }
        Ok(())
    }

    fn add_account(&mut self, name: String) -> Result<(), Box<dyn Error>> {
        let name = name.trim().chars().take(40).collect::<String>();
        if name.is_empty() { return Ok(()); }
        let account = Account { id: uuid::Uuid::new_v4().to_string(), name };
        let id = account.id.clone();
        self.config.accounts.push(account);
        self.save_config()?;
        self.refresh_shell()?;
        self.switch_to(&id)?;
        Ok(())
    }

    fn rename_account(&mut self, id: &str, name: &str) -> Result<(), Box<dyn Error>> {
        let clean = name.trim().chars().take(40).collect::<String>();
        if clean.is_empty() { return Ok(()); }
        if let Some(account) = self.config.accounts.iter_mut().find(|a| a.id == id) {
            account.name = clean;
        }
        self.save_config()?;
        self.refresh_shell()?;
        Ok(())
    }

    fn remove_account(&mut self, id: &str) -> Result<(), Box<dyn Error>> {
        if self.config.accounts.len() <= 1 { return Ok(()); }
        self.config.accounts.retain(|a| a.id != id);
        let was_active = self.active_id.as_deref() == Some(id);
        self.save_config()?;
        if was_active {
            let next = self.config.accounts[0].id.clone();
            self.switch_to(&next)?;
        } else {
            self.refresh_shell()?;
        }
        // Deliberately do not delete the profile directory. User data is safer retained.
        Ok(())
    }

    fn resize_views(&self) {
        if let Some(shell) = &self.shell {
            let _ = shell.set_bounds(full_bounds());
        }
        if let Some(claude) = &self.claude {
            let _ = claude.set_bounds(content_bounds());
        }
    }
}

fn full_bounds() -> Rect {
    Rect {
        position: WebPosition::new(0.0, 0.0).into(),
        size: WebSize::new(1200.0, 800.0).into(),
    }
}

fn content_bounds() -> Rect {
    Rect {
        position: WebPosition::new(SIDEBAR_WIDTH, 0.0).into(),
        size: WebSize::new(942.0, 800.0).into(),
    }
}

fn shell_html(accounts: &[Account], active: Option<&str>) -> Result<String, Box<dyn Error>> {
    let accounts_json = serde_json::to_string(accounts)?;
    let active_json = serde_json::to_string(&active)?;
    Ok(format!(r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<style>
*{{box-sizing:border-box}}html,body{{margin:0;width:100%;height:100%;overflow:hidden;background:#171717;color:#eee;font:14px Inter,Segoe UI,sans-serif}}
.sidebar{{position:absolute;inset:0 auto 0 0;width:258px;background:#202020;border-right:1px solid #333;padding:18px 12px;display:flex;flex-direction:column}}
.brand{{display:flex;align-items:center;gap:10px;padding:5px 8px 22px;font-size:16px;font-weight:700;letter-spacing:.2px}}
.mark{{width:28px;height:28px;border-radius:9px;background:#d97757;display:grid;place-items:center;color:#171717;font-weight:900}}
.section{{color:#929292;text-transform:uppercase;font-size:10px;font-weight:700;letter-spacing:1.2px;padding:8px 9px}}
.accounts{{display:flex;flex-direction:column;gap:5px}}
.account{{display:flex;align-items:center;gap:10px;width:100%;border:0;background:transparent;color:#ddd;text-align:left;padding:10px;border-radius:9px;cursor:pointer}}
.account:hover{{background:#2b2b2b}}.account.active{{background:#34302e;color:#fff}}
.dot{{width:9px;height:9px;border-radius:50%;background:#d97757;flex:none}}
.name{{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;flex:1}}
.active-tag{{font-size:10px;color:#d9a08d}}
.add{{margin-top:8px;padding:10px;border:1px dashed #555;border-radius:9px;background:transparent;color:#bbb;text-align:left;cursor:pointer}}
.add:hover{{border-color:#d97757;color:#fff}}
.footer{{margin-top:auto;border-top:1px solid #363636;padding:13px 8px 3px;color:#888;font-size:11px;line-height:1.5}}
.header{{position:absolute;left:258px;right:0;top:0;height:48px;background:#1d1d1d;border-bottom:1px solid #303030;display:flex;align-items:center;padding:0 18px;color:#aaa;font-size:12px}}
.blank{{position:absolute;left:258px;right:0;top:48px;bottom:0;background:#1b1b1b;z-index:-1}}
</style></head>
<body>
<aside class="sidebar">
 <div class="brand"><div class="mark">C</div><span>Claude Switcher</span></div>
 <div class="section">Your accounts</div>
 <div id="accounts" class="accounts"></div>
 <button class="add" onclick="addAccount()">＋ Add account</button>
 <div class="footer">Each account has its own saved sign-in.<br>Switching keeps profiles separate.</div>
</aside>
<div class="header">CLAUDE&nbsp; / &nbsp;<span id="current">Loading account…</span></div>
<div class="blank"></div>
<script>
const initialAccounts = {accounts_json};
const initialActive = {active_json};
function send(message) {{ window.ipc.postMessage(message); }}
function renderAccounts(accounts, active) {{
 const root=document.getElementById('accounts'); root.innerHTML='';
 for (const a of accounts) {{
   const b=document.createElement('button'); b.className='account'+(a.id===active?' active':'');
   const dot=document.createElement('span'); dot.className='dot';
   const name=document.createElement('span'); name.className='name'; name.textContent=a.name;
   b.append(dot,name);
   if(a.id===active) {{ const tag=document.createElement('span'); tag.className='active-tag'; tag.textContent='ACTIVE'; b.append(tag); }}
   b.onclick=()=>send('switch:'+a.id);
   b.oncontextmenu=(e)=>{{e.preventDefault(); const choice=prompt('Rename this account, or type DELETE to remove it:',a.name); if(choice===null)return; if(choice.trim().toUpperCase()==='DELETE')send('remove:'+a.id); else send('rename:'+a.id+'|'+choice); }};
   root.append(b);
 }}
 const current=accounts.find(a=>a.id===active); document.getElementById('current').textContent=current?current.name:'No account';
}}
function addAccount() {{ const name=prompt('Name this Claude account:'); if(name && name.trim()) send('add:'+name.trim()); }}
renderAccounts(initialAccounts,initialActive);
</script></body></html>"#))
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() { return; }
        let attrs = Window::default_attributes()
            .with_title("Claude Switcher")
            .with_inner_size(LogicalSize::new(1200.0, 800.0))
            .with_min_inner_size(LogicalSize::new(850.0, 560.0));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => w,
            Err(e) => { eprintln!("Window creation failed: {e}"); event_loop.exit(); return; }
        };
        let html = match shell_html(&self.config.accounts, self.active_id.as_deref()) {
            Ok(h) => h,
            Err(e) => { eprintln!("UI creation failed: {e}"); event_loop.exit(); return; }
        };
        let proxy = self.proxy.clone();
        let shell = match WebViewBuilder::new()
            .with_html(&html)
            .with_bounds(full_bounds())
            .with_ipc_handler(move |request: Request<String>| {
                let message = request.body().to_string();
                let event = if let Some(v) = message.strip_prefix("switch:") {
                    Some(UserEvent::Switch(v.to_string()))
                } else if let Some(v) = message.strip_prefix("add:") {
                    Some(UserEvent::Add(v.to_string()))
                } else if let Some(v) = message.strip_prefix("remove:") {
                    Some(UserEvent::Remove(v.to_string()))
                } else if let Some(v) = message.strip_prefix("rename:") {
                    v.split_once('|').map(|(id, name)| UserEvent::Rename(id.to_string(), name.to_string()))
                } else { None };
                if let Some(event) = event { let _ = proxy.send_event(event); }
            })
            .build_as_child(&window) {
                Ok(v) => v,
                Err(e) => { eprintln!("Shell WebView creation failed: {e}"); event_loop.exit(); return; }
            };
        self.window = Some(window);
        self.shell = Some(shell);
        if let Some(id) = self.active_id.clone() {
            if let Err(e) = self.switch_to(&id) { eprintln!("Could not open Claude profile: {e}"); }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        let result = match event {
            UserEvent::Switch(id) => self.switch_to(&id),
            UserEvent::Add(name) => self.add_account(name),
            UserEvent::Rename(id, name) => self.rename_account(&id, &name),
            UserEvent::Remove(id) => self.remove_account(&id),
        };
        if let Err(e) = result { eprintln!("Account action failed: {e}"); }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => self.resize_views(),
            WindowEvent::ScaleFactorChanged { .. } => self.resize_views(),
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let mut app = App::new(proxy)?;
    event_loop.run_app(&mut app)?;
    Ok(())
}
