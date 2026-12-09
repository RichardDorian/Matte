//! Voice commands for TV OS using one allowlisted, self-hosted audio model.
//! The microphone is sampled only after the remote's Assistant button is used.

slint::include_modules!();

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc, time::Duration};
use tvos_app::{Action, App, AppInfo, Event, SystemEvent, SystemRequest};
use tvos_settings::{AssistantProtocol, Store};

const ALLOWED_MODEL: &str = "Qwen/Qwen2.5-Omni-7B";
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
    let model = if tvos_settings::supported_assistant_model(&settings.assistant_model) {
        settings.assistant_model.trim().to_string()
    } else {
        String::new()
    };
    let configured = !settings.assistant_server.trim().is_empty()
        && settings.assistant_protocol == AssistantProtocol::OpenAiCompatible
        && model == ALLOWED_MODEL;
    let status = if configured {
        format!("Ready · {}", settings.assistant_server)
    } else {
        "Set an OpenAI-compatible server and the approved audio model in Settings › Assistant."
            .into()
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
            self.status = format!(
                "Only {ALLOWED_MODEL} is approved for voice commands. Configure it in Settings."
            );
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
                "Choose the approved audio model in Settings > Assistant.".into()
            },
            kind: 3,
            ..Default::default()
        };
        let rows = if self.configured {
            vec![
                first,
                SettingRow {
                    label: "Assistant settings".into(),
                    description: "Self-hosted server and approved model".into(),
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
    if protocol != AssistantProtocol::OpenAiCompatible || model != ALLOWED_MODEL {
        return Err(format!("Voice commands require the approved model {ALLOWED_MODEL} on an OpenAI-compatible server."));
    }
    let audio = format!("data:audio/wav;base64,{}", BASE64.encode(wav));
    let catalog = apps
        .iter()
        .filter(|a| a.error.is_none())
        .map(|a| format!("{} = {}", a.id, a.name))
        .collect::<Vec<_>>()
        .join("\n");
    let prompt = format!(
        "You are the voice agent named {agent_name} for TV OS. The viewer wants to control this TV. The only supported action is opening an installed app. Installed apps (id = display name):\n{catalog}\n\nReturn exactly one JSON object and no markdown: {{\"action\":\"open_app\",\"app_id\":\"exact installed id\"}} when the spoken request clearly asks to open an app; otherwise {{\"action\":\"none\"}}. Understand the audio directly, including a leading wake phrase such as OK TV or OK {agent_name}. Never invent ids and never claim an app is installed unless it appears in the list."
    );
    let body = serde_json::json!({
        "model": model,
        "messages": [{"role":"user","content":[
            {"type":"audio_url","audio_url":{"url":audio}},
            {"type":"text","text":prompt}
        ]}],
        "modalities": ["text"],
        "temperature": 0,
        "max_tokens": 120
    })
    .to_string();
    let headers = api_key
        .map(|key| vec![("Authorization".into(), format!("Bearer {key}"))])
        .unwrap_or_default();
    let response = tvos_http::Client::new(Duration::from_secs(8), Duration::from_secs(90))
        .post(
            &format!("{server}/v1/chat/completions"),
            &headers,
            &body,
            MAX_REPLY_BYTES,
        )
        .map_err(|_| {
            "Couldn't reach the approved audio model. Check its server and try again.".to_string()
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
        .any(|app| app.id == id && app.error.is_none())
        .then(|| id.to_string())
        .map(Some)
        .ok_or_else(|| "That app isn't installed on this TV.".to_string())
}

fn extract_json(text: &str) -> Option<serde_json::Value> {
    if let Ok(value) = serde_json::from_str(text.trim()) {
        return Some(value);
    }
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(&text[start..=end]).ok()
}

#[cfg(test)]
mod tests {
    use super::{extract_json, wav_pcm16_mono};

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
    }
}
