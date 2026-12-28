//! The current Discord call, through the local connection the Discord desktop app offers.
//!
//! Sign-in uses the Discord application named in `.env`, with PKCE instead of a client secret.
//! `Client` holds the conversation and does no input or output, so tests can drive it.

use std::{
    collections::HashMap,
    convert::Infallible,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
use windows::{
    Foundation::Uri,
    Storage::Streams::UnicodeEncoding,
    Web::Http::{HttpClient, HttpStringContent},
    Win32::{
        Foundation::HANDLE,
        Security::Cryptography::{
            BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash,
        },
        System::Pipes::PeekNamedPipe,
    },
    core::HSTRING,
};

use crate::{
    AppState,
    db::now_ms,
    error::{Error, Result},
    win::{init_com, protect, unprotect},
};

/// Set by build.rs. Not a secret: Discord shows it to anyone who signs in.
const CLIENT_ID: Option<&str> = option_env!("DISCORD_CLIENT_ID");
const TOKEN_URL: &str = "https://discord.com/api/oauth2/token";
/// Must be registered in the Discord application. Nothing ever listens there.
const REDIRECT: &str = "http://localhost";
const SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "rpc.voice.write"];
/// Key of the stored sign-in.
const SECRET: &str = "discord";
const CHANNEL_EVENTS: [&str; 5] =
    ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];
/// Renew sign-ins that would end within a day.
const RENEW_BEFORE_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_FRAME: usize = 16 * 1024 * 1024;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Built without an application id.
    #[default]
    Off,
    /// The Discord app is not running, or refused the connection.
    Closed,
    SignedOut,
    /// Waiting for the user to accept in Discord.
    SigningIn,
    Ready,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    status: Status,
    error: Option<String>,
    call: Option<Call>,
    muted: bool,
    deafened: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Call {
    #[serde(skip)]
    channel: String,
    #[serde(skip)]
    guild: String,
    name: String,
    /// `None` for private calls, and until Discord answers.
    server: Option<Server>,
    users: Vec<User>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Server {
    name: String,
    icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct User {
    id: String,
    name: String,
    avatar: String,
    muted: bool,
    deafened: bool,
    speaking: bool,
}

impl User {
    fn read(state: &Value) -> Option<Self> {
        let user = &state["user"];
        let id = user["id"].as_str()?;
        let avatar = match user["avatar"].as_str() {
            Some(hash) => format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=128"),
            None => {
                let picture = (id.parse::<u64>().unwrap_or(0) >> 22) % 6;
                format!("https://cdn.discordapp.com/embed/avatars/{picture}.png")
            }
        };
        let voice = |key: &str| state["voice_state"][key].as_bool().unwrap_or(false);
        let name = [&state["nick"], &user["global_name"], &user["username"]]
            .into_iter()
            .find_map(|name| name.as_str().filter(|n| !n.is_empty()));
        Some(Self {
            id: id.into(),
            name: name.unwrap_or("Someone").into(),
            avatar,
            muted: voice("mute") || voice("self_mute"),
            deafened: voice("deaf") || voice("self_deaf"),
            speaking: false,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Action {
    SignIn,
    /// Only the given values change.
    Voice { muted: Option<bool>, deafened: Option<bool> },
    Leave,
}

type Reply = mpsc::Sender<Result<()>>;

pub struct Discord {
    view: Mutex<View>,
    jobs: mpsc::Sender<(Action, Reply)>,
    inbox: Mutex<Option<mpsc::Receiver<(Action, Reply)>>>,
}

impl Default for Discord {
    fn default() -> Self {
        let (jobs, inbox) = mpsc::channel();
        Self { view: Default::default(), jobs, inbox: Mutex::new(Some(inbox)) }
    }
}

/// What the caller of `Client::handle` has to do next.
#[derive(Debug, PartialEq)]
enum Next {
    Nothing,
    /// Discord is ready for the sign-in.
    Identify,
    /// The user accepted. Trade this code for a token.
    Exchange(String),
    /// The stored token no longer works.
    Rejected,
}

#[derive(Default)]
struct Client {
    view: View,
    /// Messages to send, oldest first.
    out: Vec<Value>,
    waiting: HashMap<String, Reply>,
    sent: u64,
}

impl Client {
    fn send(&mut self, command: &str, args: Value) -> String {
        self.sent += 1;
        let nonce = self.sent.to_string();
        self.out.push(json!({ "cmd": command, "args": args, "nonce": nonce }));
        nonce
    }

    fn listen(&mut self, command: &str, event: &str, args: Value) {
        self.send(command, args);
        self.out.last_mut().unwrap()["evt"] = event.into();
    }

    fn authenticate(&mut self, token: &str) {
        self.send("AUTHENTICATE", json!({ "access_token": token }));
    }

    fn sign_in(&mut self, client_id: &str, challenge: &str) {
        self.view.status = Status::SigningIn;
        self.view.error = None;
        let args = json!({
            "client_id": client_id,
            "scopes": SCOPES,
            "code_challenge": challenge,
            "code_challenge_method": "S256",
        });
        self.send("AUTHORIZE", args);
    }

    fn signed_out(&mut self, error: Option<String>) {
        self.view = View { status: Status::SignedOut, error, ..View::default() };
    }

    /// Runs an action other than signing in, and answers `reply` when Discord does.
    fn act(&mut self, action: Action, reply: Reply) {
        if self.view.status != Status::Ready {
            let _ = reply.send(Err(Error::msg("Discord is not connected")));
            return;
        }
        let nonce = match action {
            Action::Voice { muted, deafened } => {
                let mut args = json!({});
                if let Some(muted) = muted {
                    args["mute"] = muted.into();
                }
                if let Some(deafened) = deafened {
                    args["deaf"] = deafened.into();
                }
                self.send("SET_VOICE_SETTINGS", args)
            }
            Action::Leave => self.send("SELECT_VOICE_CHANNEL", json!({ "channel_id": null })),
            Action::SignIn => return,
        };
        self.waiting.insert(nonce, reply);
    }

    fn handle(&mut self, message: &Value) -> Next {
        let data = &message["data"];
        let command = message["cmd"].as_str().unwrap_or_default();
        let event = message["evt"].as_str().unwrap_or_default();
        let reply = message["nonce"].as_str().and_then(|nonce| self.waiting.remove(nonce));

        if event == "ERROR" {
            let text = data["message"].as_str().unwrap_or("Discord refused that").to_owned();
            log::warn!("discord refused {command}: {text}");
            if let Some(reply) = reply {
                let _ = reply.send(Err(Error::msg(text)));
            } else if command == "AUTHORIZE" {
                // Discord blames the request, but the cause is the application's own setup.
                let missing = text.contains("Missing \"redirect_uri\"");
                let help = format!("The Discord application has no saved redirect. Add {REDIRECT} on its OAuth2 page and save.");
                self.signed_out(Some(if missing { help } else { text }));
            } else if command == "AUTHENTICATE" {
                return Next::Rejected;
            }
            return Next::Nothing;
        }
        if let Some(reply) = reply {
            let _ = reply.send(Ok(()));
        }

        match (command, event) {
            ("DISPATCH", "READY") => return Next::Identify,
            ("DISPATCH", "VOICE_CHANNEL_SELECT") => {
                if data["channel_id"].is_null() {
                    self.set_call(&Value::Null);
                } else {
                    self.send("GET_SELECTED_VOICE_CHANNEL", json!({}));
                }
            }
            ("DISPATCH", "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE") => {
                if let (Some(call), Some(mut user)) = (&mut self.view.call, User::read(data)) {
                    match call.users.iter_mut().find(|u| u.id == user.id) {
                        Some(known) => {
                            user.speaking = known.speaking;
                            *known = user;
                        }
                        None => call.users.push(user),
                    }
                }
            }
            ("DISPATCH", "VOICE_STATE_DELETE") => {
                if let (Some(call), Some(id)) = (&mut self.view.call, data["user"]["id"].as_str()) {
                    call.users.retain(|user| user.id != id);
                }
            }
            ("DISPATCH", "SPEAKING_START" | "SPEAKING_STOP") => {
                let users = self.view.call.iter_mut().flat_map(|call| &mut call.users);
                for user in users.filter(|user| data["user_id"] == user.id.as_str()) {
                    user.speaking = event == "SPEAKING_START";
                }
            }
            ("DISPATCH", "VOICE_SETTINGS_UPDATE") | ("GET_VOICE_SETTINGS" | "SET_VOICE_SETTINGS", _) => {
                if let Some(muted) = data["mute"].as_bool() {
                    self.view.muted = muted;
                }
                if let Some(deafened) = data["deaf"].as_bool() {
                    self.view.deafened = deafened;
                }
            }
            ("AUTHORIZE", _) => {
                if let Some(code) = data["code"].as_str() {
                    return Next::Exchange(code.to_owned());
                }
            }
            ("AUTHENTICATE", _) => {
                self.view = View { status: Status::Ready, ..View::default() };
                self.listen("SUBSCRIBE", "VOICE_CHANNEL_SELECT", json!({}));
                self.listen("SUBSCRIBE", "VOICE_SETTINGS_UPDATE", json!({}));
                self.send("GET_VOICE_SETTINGS", json!({}));
                self.send("GET_SELECTED_VOICE_CHANNEL", json!({}));
            }
            ("GET_SELECTED_VOICE_CHANNEL", _) => self.set_call(data),
            ("GET_GUILD", _) => {
                // The user may have moved to another server since the question.
                let call = self.view.call.as_mut().filter(|call| data["id"] == call.guild.as_str());
                if let (Some(call), Some(name)) = (call, data["name"].as_str()) {
                    let icon = data["icon_url"].as_str().filter(|url| !url.is_empty());
                    call.server = Some(Server { name: name.into(), icon: icon.map(Into::into) });
                }
            }
            ("SELECT_VOICE_CHANNEL", _) if data.is_null() => self.set_call(data),
            _ => {}
        }
        Next::Nothing
    }

    /// Switches to the call in a channel answer, or to none when it is null.
    fn set_call(&mut self, channel: &Value) {
        let before = self.view.call.take();
        let id = channel["id"].as_str();
        let same = before.as_ref().is_some_and(|call| Some(call.channel.as_str()) == id);
        if let (Some(call), false) = (&before, same) {
            for event in CHANNEL_EVENTS {
                self.listen("UNSUBSCRIBE", event, json!({ "channel_id": call.channel }));
            }
        }
        let Some(id) = id else { return };
        if !same {
            for event in CHANNEL_EVENTS {
                self.listen("SUBSCRIBE", event, json!({ "channel_id": id }));
            }
            // Someone can join or leave before the events start, so read the list once more.
            self.send("GET_SELECTED_VOICE_CHANNEL", json!({}));
        }
        // Empty for private calls.
        let guild = channel["guild_id"].as_str().unwrap_or_default();
        let server = before.as_ref().filter(|call| call.guild == guild).and_then(|call| call.server.clone());
        if !same && server.is_none() && !guild.is_empty() {
            self.send("GET_GUILD", json!({ "guild_id": guild }));
        }
        let speaking = |id: &str| {
            same && before.iter().flat_map(|call| &call.users).any(|user| user.id == id && user.speaking)
        };
        let states = channel["voice_states"].as_array().map(Vec::as_slice).unwrap_or_default();
        let users = states
            .iter()
            .filter_map(User::read)
            .map(|user| User { speaking: speaking(&user.id), ..user })
            .collect();
        // Direct calls have no name.
        let name = channel["name"].as_str().filter(|name| !name.is_empty()).unwrap_or("Call");
        self.view.call = Some(Call { channel: id.into(), guild: guild.into(), name: name.into(), server, users });
    }
}

/// The connection to the Discord app.
struct Pipe(File);

impl Pipe {
    fn open() -> Option<Self> {
        /// Keeps whoever owns the pipe from acting as this user.
        const SECURITY_IDENTIFICATION: u32 = 0x10000;
        (0..10).find_map(|n| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(format!(r"\\.\pipe\discord-ipc-{n}"))
                .ok()
                .map(Self)
        })
    }

    fn write(&mut self, kind: u32, body: &[u8]) -> Result<()> {
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend(kind.to_le_bytes());
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body);
        Ok(self.0.write_all(&frame)?)
    }

    /// The next message, if one has arrived. Reading without looking first would block writing,
    /// because Windows runs one operation at a time on a pipe like this.
    fn read(&mut self) -> Result<Option<(u32, Vec<u8>)>> {
        let mut available = 0;
        unsafe { PeekNamedPipe(HANDLE(self.0.as_raw_handle()), None, 0, None, Some(&mut available), None)? };
        if available < 8 {
            return Ok(None);
        }
        let mut head = [0; 8];
        self.0.read_exact(&mut head)?;
        let [a, b, c, d, e, f, g, h] = head;
        let length = u32::from_le_bytes([e, f, g, h]) as usize;
        if length > MAX_FRAME {
            return Err(Error::msg("Discord sent a message that is too large"));
        }
        let mut body = vec![0; length];
        self.0.read_exact(&mut body)?;
        Ok(Some((u32::from_le_bytes([a, b, c, d]), body)))
    }
}

/// A sign-in, stored encrypted.
#[derive(Serialize, Deserialize)]
struct Token {
    client_id: String,
    access: String,
    refresh: String,
    expires_at: i64,
}

impl Token {
    fn load(state: &AppState, client_id: &str) -> Option<Self> {
        let stored = state.db.secret(SECRET).ok().flatten()?;
        let token: Self = serde_json::from_slice(&unprotect(&stored).ok()?).ok()?;
        (token.client_id == client_id).then_some(token)
    }

    fn save(&self, state: &AppState) -> Result<()> {
        state.db.set_secret(SECRET, Some(&protect(&serde_json::to_vec(self)?)?))
    }

    /// Asks Discord for a token. The inner error is Discord saying no, the outer one is not
    /// getting an answer.
    fn request(client_id: &str, fields: &[(&str, &str)]) -> Result<std::result::Result<Self, String>> {
        let form: Vec<String> = [("client_id", client_id)]
            .iter()
            .chain(fields)
            .map(|(name, value)| format!("{name}={}", encode(value)))
            .collect();
        let answer: Value = serde_json::from_str(&post_form(TOKEN_URL, &form.join("&"))?)
            .map_err(|_| Error::msg("Discord gave an unexpected answer"))?;
        let text = |key: &str| answer[key].as_str().map(str::to_owned);
        Ok(match (text("access_token"), text("refresh_token")) {
            (Some(access), Some(refresh)) => Ok(Self {
                client_id: client_id.into(),
                access,
                refresh,
                expires_at: now_ms() + answer["expires_in"].as_i64().unwrap_or(0) * 1000,
            }),
            _ => Err(text("error_description")
                .or_else(|| text("error"))
                .or_else(|| text("message"))
                .unwrap_or_else(|| "Discord refused the sign-in".into())),
        })
    }

    fn renew(&self) -> Result<std::result::Result<Self, String>> {
        Self::request(&self.client_id, &[("grant_type", "refresh_token"), ("refresh_token", &self.refresh)])
    }
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn post_form(url: &str, form: &str) -> Result<String> {
    init_com();
    let client = HttpClient::new()?;
    client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("Notch/0.1"))?;
    let content = HttpStringContent::CreateFromStringWithEncodingAndMediaType(
        &HSTRING::from(form),
        UnicodeEncoding::Utf8,
        &HSTRING::from("application/x-www-form-urlencoded"),
    )?;
    let response = client.PostAsync(&Uri::CreateUri(&HSTRING::from(url))?, &content)?.join()?;
    Ok(response.Content()?.ReadAsStringAsync()?.join()?.to_string_lossy())
}

/// A new PKCE verifier. Its hash goes out with the request, and the verifier itself with the code.
fn verifier() -> Result<String> {
    let mut random = [0; 32];
    unsafe { BCryptGenRandom(None, &mut random, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok()? };
    Ok(URL_SAFE_NO_PAD.encode(random))
}

fn challenge(verifier: &str) -> Result<String> {
    let mut hash = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, verifier.as_bytes(), &mut hash).ok()? };
    Ok(URL_SAFE_NO_PAD.encode(hash))
}

pub fn watch(app: AppHandle) {
    const RETRY: Duration = Duration::from_secs(3);
    let Some(client_id) = CLIENT_ID else { return };
    thread::Builder::new()
        .name("discord".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            let inbox = state.discord.inbox.lock().unwrap().take().expect("discord is watched once");
            loop {
                let error = Pipe::open()
                    .and_then(|pipe| talk(&app, pipe, client_id, &inbox).err())
                    .map(|e| e.to_string());
                publish(&app, &View { status: Status::Closed, error, ..View::default() });
                let until = Instant::now() + RETRY;
                while let Ok((_, reply)) = inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    let _ = reply.send(Err(Error::msg("Discord is not connected")));
                }
            }
        })
        .expect("could not start the discord thread");
}

fn publish(app: &AppHandle, view: &View) {
    let state = app.state::<AppState>();
    let mut known = state.discord.view.lock().unwrap();
    if *known != *view {
        *known = view.clone();
        let _ = app.emit("discord", view);
    }
}

/// Runs one connection until it fails or Discord closes it.
fn talk(app: &AppHandle, mut pipe: Pipe, client_id: &str, inbox: &mpsc::Receiver<(Action, Reply)>) -> Result<Infallible> {
    let state = app.state::<AppState>();
    let mut client = Client::default();
    client.view.status = Status::Closed;
    let mut token = Token::load(&state, client_id);
    let mut renewed = false;
    let mut secret = String::new();
    pipe.write(HANDSHAKE, json!({ "v": 1, "client_id": client_id }).to_string().as_bytes())?;

    loop {
        while let Some((kind, body)) = pipe.read()? {
            match kind {
                PING => pipe.write(PONG, &body)?,
                CLOSE => {
                    let reason: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let text = reason["message"].as_str().filter(|text| !text.is_empty());
                    return Err(Error::msg(text.unwrap_or("Discord closed the connection")));
                }
                FRAME => {
                    let next = client.handle(&serde_json::from_slice(&body)?);
                    let expired = token.as_ref().is_some_and(|t| t.expires_at - now_ms() < RENEW_BEFORE_MS);
                    let renew = match next {
                        Next::Nothing => false,
                        Next::Identify => {
                            match &token {
                                None => client.signed_out(None),
                                Some(token) if !expired => client.authenticate(&token.access),
                                Some(_) => {}
                            }
                            expired
                        }
                        Next::Rejected => true,
                        Next::Exchange(code) => {
                            let fields = [
                                ("grant_type", "authorization_code"),
                                ("code", code.as_str()),
                                ("redirect_uri", REDIRECT),
                                ("code_verifier", secret.as_str()),
                            ];
                            match Token::request(client_id, &fields) {
                                Ok(Ok(new)) => {
                                    new.save(&state)?;
                                    client.authenticate(&new.access);
                                    token = Some(new);
                                    renewed = true;
                                }
                                Ok(Err(text)) => client.signed_out(Some(text)),
                                Err(e) => client.signed_out(Some(e.to_string())),
                            }
                            false
                        }
                    };
                    if renew {
                        // Once is enough: a fresh token that fails means the user has to sign in.
                        let answer = match token.take().filter(|_| !renewed) {
                            Some(old) => old.renew()?,
                            None => Err("Sign in to Discord again".into()),
                        };
                        renewed = true;
                        match answer {
                            Ok(new) => {
                                new.save(&state)?;
                                client.authenticate(&new.access);
                                token = Some(new);
                            }
                            Err(text) => {
                                state.db.set_secret(SECRET, None)?;
                                client.signed_out(Some(text));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for message in std::mem::take(&mut client.out) {
            pipe.write(FRAME, message.to_string().as_bytes())?;
        }
        // Until Discord answers, keep showing why the last connection ended.
        if client.view.status != Status::Closed {
            publish(app, &client.view);
        }

        // Waiting for an action doubles as the pause between looks at the pipe.
        match inbox.recv_timeout(Duration::from_millis(40)) {
            Ok((Action::SignIn, reply)) => {
                if client.view.status == Status::SignedOut {
                    secret = verifier()?;
                    renewed = false;
                    client.sign_in(client_id, &challenge(&secret)?);
                }
                let _ = reply.send(Ok(()));
            }
            Ok((action, reply)) => client.act(action, reply),
            Err(_) => {}
        }
    }
}

#[tauri::command]
pub fn get_discord(state: State<AppState>) -> View {
    state.discord.view.lock().unwrap().clone()
}

#[tauri::command(async)]
pub fn discord_action(state: State<AppState>, action: Action) -> Result<()> {
    let (reply, answer) = mpsc::channel();
    state.discord.jobs.send((action, reply)).map_err(|_| Error::msg("The Discord connection stopped"))?;
    answer.recv_timeout(Duration::from_secs(10)).map_err(|_| Error::msg("Discord did not answer"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(id: &str, nick: &str) -> Value {
        json!({
            "nick": nick,
            "voice_state": { "mute": false, "deaf": false, "self_mute": true, "self_deaf": false },
            "user": { "id": id, "username": "name", "avatar": "abc" },
        })
    }

    fn event(name: &str, data: Value) -> Value {
        json!({ "cmd": "DISPATCH", "evt": name, "data": data })
    }

    /// Signed in and in a call with users 1 and 2.
    fn in_call() -> Client {
        let mut client = Client::default();
        client.handle(&json!({ "cmd": "AUTHENTICATE", "data": {} }));
        client.handle(&json!({ "cmd": "GET_SELECTED_VOICE_CHANNEL", "data": {
            "id": "10", "name": "Lounge", "voice_states": [voice("1", "Ana"), voice("2", "Bo")],
        }}));
        client
    }

    fn users(client: &Client) -> &[User] {
        &client.view.call.as_ref().unwrap().users
    }

    #[test]
    fn follows_who_is_in_the_call() {
        let mut client = in_call();
        assert_eq!(client.view.call.as_ref().unwrap().name, "Lounge");
        assert_eq!(users(&client)[0].avatar, "https://cdn.discordapp.com/avatars/1/abc.png?size=128");
        assert!(users(&client)[0].muted && !users(&client)[0].deafened);

        client.handle(&event("VOICE_STATE_CREATE", voice("3", "Cy")));
        client.handle(&event("VOICE_STATE_DELETE", voice("1", "Ana")));
        client.handle(&event("VOICE_STATE_UPDATE", voice("2", "Bob")));
        let names: Vec<_> = users(&client).iter().map(|user| user.name.as_str()).collect();
        assert_eq!(names, ["Bob", "Cy"]);
    }

    #[test]
    fn speaking_survives_other_changes() {
        let mut client = in_call();
        client.handle(&event("SPEAKING_START", json!({ "user_id": "2" })));
        client.handle(&event("VOICE_STATE_UPDATE", voice("2", "Bo")));
        assert_eq!(users(&client).iter().map(|u| u.speaking).collect::<Vec<_>>(), [false, true]);
        client.handle(&event("SPEAKING_STOP", json!({ "user_id": "2" })));
        assert!(!users(&client)[1].speaking);
    }

    #[test]
    fn changing_channel_moves_the_subscriptions() {
        let mut client = in_call();
        client.out.clear();
        client.handle(&json!({ "cmd": "GET_SELECTED_VOICE_CHANNEL", "data": { "id": "11", "name": "", "voice_states": [] } }));
        let count = |command: &str, channel: &str| {
            client.out.iter().filter(|m| m["cmd"] == command && m["args"]["channel_id"] == channel).count()
        };
        assert_eq!((count("UNSUBSCRIBE", "10"), count("SUBSCRIBE", "11")), (5, 5));
        assert_eq!(client.view.call.as_ref().unwrap().name, "Call");

        client.handle(&event("VOICE_CHANNEL_SELECT", json!({ "channel_id": null })));
        assert_eq!(client.view.call, None);
    }

    #[test]
    fn shows_the_server_of_the_call() {
        let mut client = in_call();
        let join = |channel: &str, guild: Value| {
            json!({ "cmd": "GET_SELECTED_VOICE_CHANNEL", "data": { "id": channel, "guild_id": guild, "name": "Room", "voice_states": [] } })
        };
        let asked = |client: &mut Client| std::mem::take(&mut client.out).iter().filter(|m| m["cmd"] == "GET_GUILD").count();
        let server = |client: &Client| client.view.call.as_ref().unwrap().server.clone().map(|server| server.name);

        client.handle(&join("20", "7".into()));
        assert_eq!(asked(&mut client), 1);
        client.handle(&json!({ "cmd": "GET_GUILD", "data": { "id": "8", "name": "Old" } }));
        assert_eq!(server(&client), None);
        client.handle(&json!({ "cmd": "GET_GUILD", "data": { "id": "7", "name": "Friends", "icon_url": null } }));
        assert_eq!(server(&client).as_deref(), Some("Friends"));

        // Another channel of the same server keeps it, a private call does not.
        client.handle(&join("21", "7".into()));
        assert_eq!((asked(&mut client), server(&client).as_deref()), (0, Some("Friends")));
        client.handle(&join("22", Value::Null));
        assert_eq!((asked(&mut client), server(&client)), (0, None));
    }

    #[test]
    fn actions_send_only_what_changed_and_report_errors() {
        let mut client = in_call();
        client.out.clear();
        let action: Action = serde_json::from_str(r#"{"type":"voice","muted":true}"#).unwrap();
        let (reply, answer) = mpsc::channel();
        client.act(action, reply);
        assert_eq!(client.out[0]["cmd"], "SET_VOICE_SETTINGS");
        assert_eq!(client.out[0]["args"], json!({ "mute": true }));

        let nonce = client.out[0]["nonce"].clone();
        client.handle(&json!({ "cmd": "SET_VOICE_SETTINGS", "evt": "ERROR", "nonce": nonce, "data": { "message": "No" } }));
        assert_eq!(answer.try_recv().unwrap().unwrap_err().to_string(), "No");
    }

    #[test]
    fn sign_in_reports_the_code_and_refusals() {
        let mut client = Client::default();
        client.sign_in("5", "hash");
        assert_eq!(client.handle(&json!({ "cmd": "AUTHORIZE", "data": { "code": "xyz" } })), Next::Exchange("xyz".into()));
        client.handle(&json!({ "cmd": "AUTHORIZE", "evt": "ERROR", "data": { "message": "Denied" } }));
        assert_eq!((client.view.status, client.view.error.as_deref()), (Status::SignedOut, Some("Denied")));
        let missing = r#"OAuth2 Error: invalid_request: Missing "redirect_uri" in request."#;
        client.handle(&json!({ "cmd": "AUTHORIZE", "evt": "ERROR", "data": { "message": missing } }));
        assert!(client.view.error.as_ref().unwrap().contains(REDIRECT));
        assert_eq!(client.handle(&json!({ "cmd": "AUTHENTICATE", "evt": "ERROR", "data": {} })), Next::Rejected);
    }

    #[test]
    fn challenge_matches_the_pkce_standard() {
        // The example from RFC 7636, appendix B.
        let hash = challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        assert_eq!(hash, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(verifier().unwrap().len(), 43);
        assert_eq!(encode("http://localhost"), "http%3A%2F%2Flocalhost");
    }

    /// Needs the Discord app and internet: `cargo test discord -- --ignored`.
    #[test]
    #[ignore]
    fn discord_answers() {
        let mut pipe = Pipe::open().expect("Discord is not running");
        pipe.write(HANDSHAKE, br#"{"v":1,"client_id":"1"}"#).unwrap();
        let frame = (0..100).find_map(|_| {
            thread::sleep(Duration::from_millis(50));
            pipe.read().unwrap()
        });
        let (kind, body) = frame.expect("no answer");
        println!("pipe: {kind} {}", String::from_utf8_lossy(&body));
        assert_eq!(kind, CLOSE);

        let refused = Token::request("1", &[("grant_type", "refresh_token"), ("refresh_token", "x")]).unwrap();
        println!("web: {:?}", refused.as_ref().err());
        assert!(refused.is_err());
    }
}
