//! Voice commands for TV OS through a user-configured self-hosted model server.
//! The microphone is sampled only after the remote's Assistant button is used.

slint::include_modules!();

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc, time::Duration};
use tvos_app::{Action, App, AppInfo, Event, SystemEvent, SystemRequest};
use tvos_settings::{AssistantProtocol, Store};

const SAMPLE_RATE: u32 = 16_000;
const RECORD_SECONDS: usize = 6;
const MAX_REPLY_BYTES: u64 = 512 * 1024;

struct Assistant {
    app: App,
    ui: slint::Weak<AssistantWindow>,
    rows: Rc<VecModel<SettingRow>>,
    apps: Vec<AppInfo>,
    status: String,
    agent_name: String,
    model: String,
    configured: bool,
    busy: bool,
    selected: usize,
}

thread_local! { static STATE: RefCell<Option<Assistant>> = const { RefCell::new(None) }; }

fn with(f: impl FnOnce(&mut Assistant)) {
    STATE.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            f(state);
            state.sync();
        }
    });
}

fn later(f: impl FnOnce(&mut Assistant) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with(f));
}

fn main() {
    let app = match tvos_app::start() {
        Ok(app) => app,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(2);
        }
    };
    let (agent_name, model, configured, status) = configuration();
    let ui = AssistantWindow::new().expect("window");
    ui.set_reduce_motion(app.preferences().reduce_motion);
    let state = Assistant {
        app: app.clone(),
        ui: ui.as_weak(),
        rows: Rc::new(VecModel::default()),
        apps: Vec::new(),
        status,
        agent_name,
        model,
        configured,
        busy: false,
        selected: 0,
    };
    ui.set_actions(ModelRc::from(state.rows.clone()));
    STATE.with(|s| *s.borrow_mut() = Some(state));
    with(|_| {});
    app.system(SystemRequest::Subscribe);
    app.on_event(|event| with(|s| s.event(event)));
    ui.show().expect("show");
    if let Err(e) = app.run() {
        log::error!("{e}");
    }
}

fn configuration() -> (String, String, bool, String) {
    let settings = Store::open();
    let settings = settings.get();
    let model = settings.assistant_model.trim().to_string();
    let configured = !settings.assistant_server.trim().is_empty() && !model.is_empty();
    let status = if configured {
        format!("Ready · {}", settings.assistant_server)
    } else {
        "Set a self-hosted server and an audio-capable model in Settings › Assistant.".into()
    };
    let agent_name = if settings.assistant_name.trim().is_empty() {
        "TV".into()
    } else {
        settings.assistant_name.trim().to_string()
    };
    (agent_name, model, configured, status)
}

impl Assistant {
    fn event(&mut self, event: Event) {
        match event {
            Event::Open(uri) => {
                self.refresh_configuration();
                if uri
                    .as_deref()
                    .is_some_and(|u| u.starts_with("assistant://listen"))
                {
                    self.listen();
                }
            }
            Event::Action {
                action,
                repeat: false,
            } => self.action(action),
            Event::System(SystemEvent::Apps { apps }) => self.apps = apps,
            Event::Preferences(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_reduce_motion(p.reduce_motion);
                }
            }
            Event::Stop
            | Event::Visible(_)
            | Event::PlaybackProgress(_)
            | Event::PlaybackEnded(_)
            | Event::Audio(_)
            | Event::ResolveChannel { .. }
            | Event::RefreshLineup { .. }
            | Event::TextEntered { .. }
            | Event::Action { repeat: true, .. }
            | Event::System(_) => {}
        }
    }

    fn refresh_configuration(&mut self) {
        (self.agent_name, self.model, self.configured, self.status) = configuration();
    }

    fn action(&mut self, action: Action) {
        match action {
            Action::Up | Action::Down => self.selected = if action == Action::Up { 0 } else { 1 },
            Action::Ok if self.selected == 0 && !self.configured => {
                self.app.open_uri("settings:assistant");
            }
            Action::Ok if self.selected == 0 => self.listen(),
            Action::Ok if self.selected == 1 => self.app.open_uri("settings:assistant"),
            Action::Assistant => self.listen(),
            Action::Back => self.app.close(),
            _ => {}
        }
    }

    fn listen(&mut self) {
        if self.busy {
            return;
        }
        self.refresh_configuration();
        if !self.configured {
            self.status = "Configure an audio-capable model in Settings.".into();
            self.app.open_uri("settings:assistant");
            return;
        }
        if self.apps.is_empty() {
            self.app.system(SystemRequest::Subscribe);
            self.status = "Loading installed apps…".into();
            return;
        }

        let settings = Store::open().get().clone();
        let server = settings.assistant_server.trim_end_matches('/').to_string();
        let model = settings.assistant_model;
        let agent_name = self.agent_name.clone();
        let apps = self.apps.clone();
        let protocol = settings.assistant_protocol;
        let api_key = tvos_settings::assistant_api_key();
        self.busy = true;
        self.status = "Listening · speak a command now".into();

        let _ = std::thread::Builder::new()
            .name("assistant-voice-command".into())
            .spawn(move || {
                let result = capture_wav().and_then(|wav| {
                    interpret_command(&server, &model, &agent_name, protocol, api_key, &wav, &apps)
                });
                later(move |s| {
                    s.busy = false;
                    match result {
                        Ok(Some(id)) => {
                            s.status = format!(
                                "Opening {}…",
                                s.apps
                                    .iter()
                                    .find(|a| a.id == id)
                                    .map(|a| a.name.as_str())
                                    .unwrap_or(&id)
                            );
                            s.app.system(SystemRequest::OpenApp { id });
                        }
                        Ok(None) => {
                            s.status = "I didn't hear an app-opening command. Try again.".into()
                        }
                        Err(error) => s.status = error,
                    }
                });
            })
            .map_err(|e| {
                self.busy = false;
                self.status = format!("Couldn't start microphone capture: {e}");
            });
    }

    fn sync(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let first = SettingRow {
            label: if self.configured {
                "Listen now"
            } else {
                "Configure Assistant"
            }
            .into(),
            description: if self.configured {
                "Press OK, then say “Open Jellyfin” or another installed app.".into()
            } else {
                "Choose an audio-capable model in Settings > Assistant.".into()
            },
            kind: 3,
            ..Default::default()
        };
        let rows = if self.configured {
            vec![
                first,
                SettingRow {
                    label: "Assistant settings".into(),
                    description: "Self-hosted server and user-selected model".into(),
                    kind: 3,
                    ..Default::default()
                },
            ]
        } else {
            vec![first]
        };
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        self.rows.set_vec(rows);
        ui.set_actions(ModelRc::from(self.rows.clone()));
        ui.set_action_index(self.selected as i32);
        ui.set_status(self.status.clone().into());
        ui.set_model(self.model.clone().into());
        ui.set_agent_name(self.agent_name.clone().into());
        ui.set_wake_phrase_example(wake_phrase_example(&self.agent_name).into());
        ui.set_busy(self.busy);
        ui.set_configured(self.configured);
    }
}

fn capture_wav() -> Result<Vec<u8>, String> {
    let mut capture = tvos_alsa::Capture::open("default", SAMPLE_RATE).map_err(|_| {
        "Microphone unavailable. Check the remote or microphone connection.".to_string()
    })?;
    let total = SAMPLE_RATE as usize * RECORD_SECONDS;
    let mut samples = vec![0i16; total];
    let mut filled = 0;
    while filled < total {
        let count = capture
            .read_frames(&mut samples[filled..])
            .map_err(|_| "Microphone capture failed. Try again.".to_string())?;
        if count == 0 {
            continue;
        }
        filled += count;
    }
    Ok(wav_pcm16_mono(&samples, SAMPLE_RATE))
}

fn wav_pcm16_mono(samples: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(data_len as usize + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

fn interpret_command(
    server: &str,
    model: &str,
    agent_name: &str,
    protocol: AssistantProtocol,
    api_key: Option<String>,
    wav: &[u8],
    apps: &[AppInfo],
) -> Result<Option<String>, String> {
    if model.trim().is_empty() {
        return Err("Set a model name in Assistant settings.".into());
    }
    let audio = format!("data:audio/wav;base64,{}", BASE64.encode(wav));
    let catalog = apps
        .iter()
        .filter(|a| a.error.is_none())
        .map(|a| format!("{} = {}", a.id, a.name))
        .collect::<Vec<_>>()
        .join("\n");
    let headers = api_key
        .map(|key| vec![("Authorization".into(), format!("Bearer {key}"))])
        .unwrap_or_default();
    let prompt = command_prompt(agent_name, &catalog);
    let body = if protocol == AssistantProtocol::Ollama {
        let transcript = transcribe_ollama(server, model, &headers, wav)?;
        serde_json::json!({
            "model": model,
            "messages": [{"role":"user","content":format!("{prompt}\n\nSpoken command: {transcript}")}],
            "stream": false,
            "response_format": {"type":"json_object"},
            "temperature": 0,
            "max_tokens": 120
        })
        .to_string()
    } else {
        serde_json::json!({
            "model": model,
            "messages": [{"role":"user","content":[
                {"type":"audio_url","audio_url":{"url":audio}},
                {"type":"text","text":prompt}
            ]}],
            "modalities": ["text"],
            "response_format": {"type":"json_object"},
            "temperature": 0,
            "max_tokens": 120
        })
        .to_string()
    };
    let response = tvos_http::Client::new(Duration::from_secs(8), Duration::from_secs(180))
        .post(&protocol.chat_url(server), &headers, &body, MAX_REPLY_BYTES)
        .map_err(|_| {
            "Couldn't reach the configured model. Check its server and try again.".to_string()
        })?;
    let json: serde_json::Value = serde_json::from_slice(&response)
        .map_err(|_| "The model server returned invalid data.".to_string())?;
    let content = json["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| "The model returned no command.".to_string())?;
    let command = extract_json(content)
        .ok_or_else(|| "The model response wasn't a valid TV command.".to_string())?;
    if command["action"].as_str() != Some("open_app") {
        return Ok(None);
    }
    let id = command["app_id"]
        .as_str()
        .ok_or_else(|| "The model did not name an app.".to_string())?;
    apps.iter()
        .find(|app| {
            app.error.is_none()
                && (app.id.eq_ignore_ascii_case(id) || app.name.eq_ignore_ascii_case(id))
        })
        .map(|app| Some(app.id.clone()))
        .ok_or_else(|| "That app isn't installed on this TV.".to_string())
}

fn transcribe_ollama(
    server: &str,
    model: &str,
    headers: &tvos_http::Headers,
    wav: &[u8],
) -> Result<String, String> {
    let boundary = format!("tvos-assistant-{}", std::process::id());
    let mut body = Vec::with_capacity(wav.len() + 512);
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    };
    field("model", model);
    field("response_format", "json");
    field("prompt", "Transcribe the spoken command exactly. Include any wake phrase and keep the original language.");
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"command.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let base = server.trim_end_matches('/');
    let url = if base.ends_with("/v1") {
        format!("{base}/audio/transcriptions")
    } else {
        format!("{base}/v1/audio/transcriptions")
    };
    let response = tvos_http::Client::new(Duration::from_secs(8), Duration::from_secs(180))
        .post_bytes(
            &url,
            headers,
            &format!("multipart/form-data; boundary={boundary}"),
            &body,
            MAX_REPLY_BYTES,
        )
        .map_err(|_| {
            "Couldn't transcribe audio. Check that the selected model accepts audio.".to_string()
        })?;
    let response = String::from_utf8(response)
        .map_err(|_| "The model returned an invalid transcript.".to_string())?;
    let transcript = serde_json::from_str::<serde_json::Value>(&response)
        .ok()
        .and_then(|json| json["text"].as_str().map(str::to_string))
        .unwrap_or(response);
    let transcript = transcript
        .split_once("<asr_text>")
        .and_then(|(_, text)| text.split_once("</asr_text>").map(|(text, _)| text))
        .unwrap_or(&transcript)
        .trim()
        .to_string();
    if transcript.is_empty() {
        return Err("The microphone recording contained no speech.".into());
    }
    Ok(transcript)
}

fn command_prompt(agent_name: &str, catalog: &str) -> String {
    let wake_phrases = wake_phrase_example(agent_name);
    format!(
        "You are the TV OS voice agent named {agent_name}. The only supported action is opening an installed app. Installed apps (id = display name):\n{catalog}\n\nThe spoken request may start with the wake phrase(s) {wake_phrases}; ignore the prefix and follow the command after it. Return exactly one JSON object and no markdown: {{\"action\":\"open_app\",\"app_id\":\"exact installed id\"}} when the request clearly asks to open an installed app; otherwise {{\"action\":\"none\"}}. Never invent ids or claim an app is installed unless it appears in the list."
    )
}

fn wake_phrase_example(agent_name: &str) -> String {
    if agent_name.trim().eq_ignore_ascii_case("TV") {
        "“OK TV”".into()
    } else {
        format!("either “OK TV” or “OK {}”", agent_name.trim())
    }
}

fn extract_json(text: &str) -> Option<serde_json::Value> {
    if let Ok(value) = serde_json::from_str(text.trim()) {
        return Some(value);
    }
    let mut start = None;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' if depth > 0 => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(index);
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let candidate = &text[start.take()?..=index];
                    if let Ok(value) = serde_json::from_str(candidate) {
                        return Some(value);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{
        command_prompt, extract_json, wake_phrase_example, wav_pcm16_mono, AssistantProtocol,
    };
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        thread,
        time::Duration,
    };
    use tvos_app::{AppInfo, AppSource};

    fn mock_server(responses: Vec<String>) -> (String, thread::JoinHandle<Vec<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(false).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let task = thread::spawn(move || {
            responses
                .into_iter()
                .map(|response| {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    let request = read_request(&mut stream);
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        response.len(),
                        response
                    )
                    .unwrap();
                    request
                })
                .collect()
        });
        (address, task)
    }

    fn read_request(stream: &mut TcpStream) -> Vec<u8> {
        let mut request = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            let count = stream.read(&mut chunk).unwrap();
            if count == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..count]);
            let Some(headers_end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let headers = String::from_utf8_lossy(&request[..headers_end]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if request.len() >= headers_end + 4 + content_length {
                break;
            }
        }
        request
    }

    fn test_apps() -> Vec<AppInfo> {
        vec![AppInfo {
            id: "tvos.iptv".into(),
            name: "IPTV".into(),
            version: "1".into(),
            source: AppSource::System,
            dir: "/apps/iptv".into(),
            icon: None,
            handles: vec![],
            default_for: vec![],
            running: false,
            channels: 0,
            live_tv: false,
            live_channels: 0,
            error: None,
        }]
    }

    #[test]
    fn builds_a_valid_pcm_wav_header() {
        let wav = wav_pcm16_mono(&[0, 1, -1], 16_000);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 50);
    }

    #[test]
    fn reads_only_structured_commands() {
        assert_eq!(
            extract_json("{\"action\":\"none\"}").unwrap()["action"],
            "none"
        );
        assert_eq!(
            extract_json("Here: {\"action\":\"open_app\",\"app_id\":\"tvos.tv\"}").unwrap()
                ["app_id"],
            "tvos.tv"
        );
        assert!(extract_json("no command").is_none());
        assert_eq!(
            extract_json("Example {bad}; command: {\"action\":\"none\"}").unwrap()["action"],
            "none"
        );
    }

    #[test]
    fn prompt_separates_agent_name_from_model() {
        let prompt = command_prompt("Miguel", "tvos.jellyfin = Jellyfin");
        assert!(prompt.contains("“OK TV”"));
        assert!(prompt.contains("“OK Miguel”"));
        assert!(prompt.contains("tvos.jellyfin = Jellyfin"));
        assert_eq!(wake_phrase_example(" tv "), "“OK TV”");
        assert_eq!(
            wake_phrase_example("Miguel"),
            "either “OK TV” or “OK Miguel”"
        );
    }

    #[test]
    fn openai_compatible_host_accepts_any_audio_model_and_returns_an_installed_app() {
        let (server, task) = mock_server(vec![
            r#"{"choices":[{"message":{"content":"{\"action\":\"open_app\",\"app_id\":\"IPTV\"}"}}]}"#.into(),
        ]);
        let result = super::interpret_command(
            &server,
            "self-hosted-audio-model",
            "Miguel",
            AssistantProtocol::OpenAiCompatible,
            None,
            &wav_pcm16_mono(&[0, 0, 0], 16_000),
            &test_apps(),
        )
        .unwrap();
        assert_eq!(result.as_deref(), Some("tvos.iptv"));
        let requests = task.join().unwrap();
        let request = String::from_utf8_lossy(&requests[0]);
        assert!(request.starts_with("POST /v1/chat/completions "));
        assert!(request.contains("data:audio/wav;base64,"));
        assert!(request.contains("OK Miguel"));
    }

    #[test]
    fn ollama_audio_model_transcribes_then_opens_an_installed_app() {
        let (server, task) = mock_server(vec![
            r#"{"text":"OK Luna ouvre IPTV"}"#.into(),
            r#"{"choices":[{"message":{"content":"{\"action\":\"open_app\",\"app_id\":\"iptv\"}"}}]}"#.into(),
        ]);
        let result = super::interpret_command(
            &server,
            "user-selected-model",
            "Luna",
            AssistantProtocol::Ollama,
            None,
            &wav_pcm16_mono(&[0, 0, 0], 16_000),
            &test_apps(),
        )
        .unwrap();
        assert_eq!(result.as_deref(), Some("tvos.iptv"));
        let requests = task.join().unwrap();
        let transcript = String::from_utf8_lossy(&requests[0]);
        assert!(transcript.starts_with("POST /v1/audio/transcriptions "));
        assert!(transcript.contains("user-selected-model"));
        let command = String::from_utf8_lossy(&requests[1]);
        assert!(command.starts_with("POST /v1/chat/completions "));
        assert!(command.contains("OK Luna ouvre IPTV"));
        assert!(command.contains("user-selected-model"));
    }
}
