//! A small TV-first chat client for an Ollama server selected in Settings.
//! No model, account, cloud endpoint, or conversation history is bundled.

slint::include_modules!();

use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc, time::Duration};
use tvos_app::{Action, App, Event, TextLayout, TextRequest};
use tvos_settings::{AssistantProtocol, Settings, Store};

const MAX_HISTORY: usize = 12;
const MAX_REPLY_BYTES: u64 = 256 * 1024;

#[derive(Clone)]
struct Message {
    role: String,
    content: String,
}

struct Assistant {
    app: App,
    ui: slint::Weak<AssistantWindow>,
    messages: Vec<Message>,
    waiting_for_text: Option<u32>,
    sending: bool,
    status: String,
    model: String,
    configured: bool,
    rows: Rc<VecModel<SettingRow>>,
    chat: Rc<VecModel<ChatMessage>>,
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
    let store = Store::open();
    let settings = store.get();
    let server = settings.assistant_server.trim();
    let model = settings.assistant_model.trim();
    let status = if server.is_empty() || model.is_empty() {
        "Configure a server and model in Settings › Assistant.".to_string()
    } else {
        format!("Ready · {server}")
    };
    let ui = AssistantWindow::new().expect("window");
    ui.set_reduce_motion(app.preferences().reduce_motion);
    let state = Assistant {
        app: app.clone(),
        ui: ui.as_weak(),
        messages: Vec::new(),
        waiting_for_text: None,
        sending: false,
        status,
        model: model.to_string(),
        configured: !server.is_empty() && !model.is_empty(),
        rows: Rc::new(VecModel::default()),
        chat: Rc::new(VecModel::default()),
        selected: 0,
    };
    ui.set_actions(ModelRc::from(state.rows.clone()));
    ui.set_messages(ModelRc::from(state.chat.clone()));
    STATE.with(|s| *s.borrow_mut() = Some(state));
    with(|_| {});
    app.on_event(|event| with(|s| s.event(event)));
    ui.show().expect("show");
    if let Err(e) = app.run() {
        log::error!("{e}");
    }
}

impl Assistant {
    fn event(&mut self, event: Event) {
        match event {
            Event::Open(_) => self.refresh_configuration(),
            Event::Action {
                action,
                repeat: false,
            } => self.action(action),
            Event::TextEntered { id, text } => self.text_entered(id, text),
            Event::Preferences(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_reduce_motion(p.reduce_motion);
                }
            }
            Event::Stop
            | Event::Visible(_)
            | Event::PlaybackProgress(_)
            | Event::PlaybackEnded(_)
            | Event::System(_)
            | Event::Audio(_)
            | Event::ResolveChannel { .. }
            | Event::RefreshLineup { .. } => {}
            Event::Action { repeat: true, .. } => {}
        }
    }

    fn refresh_configuration(&mut self) {
        let store = Store::open();
        let settings = store.get();
        self.model = settings.assistant_model.clone();
        self.configured =
            !settings.assistant_server.is_empty() && !settings.assistant_model.is_empty();
        self.status = if !self.configured {
            "Configure a server and model in Settings › Assistant.".into()
        } else {
            format!("Ready · {}", settings.assistant_server)
        };
    }

    fn action(&mut self, action: Action) {
        match action {
            Action::Up | Action::Down => {
                self.selected = if action == Action::Up || self.messages.is_empty() {
                    0
                } else {
                    1
                };
            }
            Action::Ok if self.selected == 0 && !self.configured => {
                self.app.open_uri("settings:assistant");
            }
            Action::Ok if self.selected == 0 => self.ask_message(),
            Action::Ok if self.selected == 1 && !self.messages.is_empty() => {
                self.messages.clear();
                self.status = "Conversation cleared.".into();
            }
            Action::Back => self.app.close(),
            _ => {}
        }
    }

    fn ask_message(&mut self) {
        if self.sending {
            return;
        }
        let store = Store::open();
        let settings = store.get();
        if !valid_server(&settings.assistant_server) || settings.assistant_model.trim().is_empty() {
            self.app.open_uri("settings:assistant");
            self.status = "Set the server and model in Settings.".into();
            return;
        }
        let id = self.app.text_input(TextRequest {
            title: "Message".into(),
            subtitle: format!("Send to {} · Enter a prompt", settings.assistant_model),
            max_len: 4000,
            done_label: "Send".into(),
            layout: TextLayout::Text,
            ..Default::default()
        });
        self.waiting_for_text = Some(id);
    }

    fn text_entered(&mut self, id: u32, text: Option<String>) {
        if self.waiting_for_text.take() != Some(id) {
            return;
        }
        let Some(prompt) = text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
            return;
        };
        self.send(prompt);
    }

    fn send(&mut self, prompt: String) {
        let store = Store::open();
        let settings: Settings = store.get().clone();
        let server = settings.assistant_server.trim_end_matches('/').to_string();
        let model = settings.assistant_model.clone();
        let protocol = settings.assistant_protocol;
        let api_key = tvos_settings::assistant_api_key();
        if !valid_server(&server) {
            self.status = "Invalid server address. Check Settings.".into();
            return;
        }
        self.messages.push(Message {
            role: "user".into(),
            content: prompt,
        });
        self.sending = true;
        self.status = "Waiting for your model…".into();
        let mut history: Vec<_> = self
            .messages
            .iter()
            .rev()
            .take(MAX_HISTORY)
            .cloned()
            .collect();
        history.reverse();
        let body = serde_json::json!({
            "model": model,
            "messages": history.iter().map(|m| serde_json::json!({"role": m.role, "content": m.content})).collect::<Vec<_>>(),
            "stream": false
        });
        let body = body.to_string();
        std::thread::Builder::new()
            .name("assistant-chat".into())
            .spawn(move || {
                let headers = if protocol == AssistantProtocol::OpenAiCompatible {
                    api_key
                        .map(|key| vec![("Authorization".into(), format!("Bearer {key}"))])
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let result =
                    tvos_http::Client::new(Duration::from_secs(5), Duration::from_secs(180))
                        .post(
                            &protocol.chat_url(&server),
                            &headers,
                            &body,
                            MAX_REPLY_BYTES,
                        )
                        .map_err(|_| {
                            "Couldn't reach the model server. Check that it is online.".to_string()
                        })
                        .and_then(|bytes| {
                            serde_json::from_slice::<serde_json::Value>(&bytes)
                                .map_err(|_| "The server returned an invalid response.".to_string())
                        })
                        .and_then(|value| {
                            response_content(&value, protocol)
                                .ok_or_else(|| "The model returned an empty answer.".to_string())
                        });
                later(move |s| {
                    s.sending = false;
                    match result {
                        Ok(answer) => {
                            s.messages.push(Message {
                                role: "assistant".into(),
                                content: answer,
                            });
                            s.status = "Ready".into();
                        }
                        Err(error) => {
                            s.messages.pop();
                            s.status = error;
                        }
                    }
                });
            })
            .map_err(|_| {
                self.sending = false;
                self.status = "Couldn't start the request.".into();
            })
            .ok();
    }

    fn sync(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let mut rows = vec![SettingRow {
            label: if self.configured {
                "New message"
            } else {
                "Configure Assistant"
            }
            .into(),
            value: "".into(),
            description: if self.configured {
                "Ask your self-hosted model a question."
            } else {
                "Set up your server and model in Settings."
            }
            .into(),
            kind: 3,
            ..Default::default()
        }];
        if !self.messages.is_empty() {
            rows.push(SettingRow {
                label: "Clear conversation".into(),
                value: "".into(),
                description: "Remove the messages from this session.".into(),
                kind: 3,
                tone: 0,
                ..Default::default()
            });
        }
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        self.rows.set_vec(rows);
        let messages: Vec<_> = self
            .messages
            .iter()
            .map(|m| {
                let lines = (m.content.chars().count().saturating_add(69) / 70).clamp(1, 8);
                ChatMessage {
                    role: m.role.clone().into(),
                    content: m.content.clone().into(),
                    height: (55 + lines * 26) as f32,
                }
            })
            .collect();
        self.chat.set_vec(messages);
        ui.set_message_count(self.messages.len() as i32);
        if self.sending {
            self.status = "Waiting for your model…".into();
        }
        ui.set_status(self.status.clone().into());
        ui.set_model(self.model.clone().into());
        ui.set_action_index(self.selected as i32);
        let _ = &self.app;
    }
}

fn valid_server(value: &str) -> bool {
    let Ok(url) = url::Url::parse(value) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

#[cfg(test)]
mod tests {
    use super::{response_content, valid_server, AssistantProtocol};

    #[test]
    fn only_explicit_http_servers_without_credentials_are_accepted() {
        assert!(valid_server("http://192.168.1.12:11434"));
        assert!(valid_server("https://ollama.home.lan/ai"));
        for invalid in [
            "",
            "ollama.home.lan",
            "ftp://host",
            "http://user:pass@host",
            "http://host/?token=x",
        ] {
            assert!(!valid_server(invalid), "unexpectedly accepted {invalid}");
        }
    }

    #[test]
    fn response_content_is_read_from_each_supported_protocol() {
        let ollama = serde_json::json!({"message":{"content":"hello"}});
        let compatible = serde_json::json!({"choices":[{"message":{"content":"hi"}}]});
        assert_eq!(
            response_content(&ollama, AssistantProtocol::Ollama).as_deref(),
            Some("hello")
        );
        assert_eq!(
            response_content(&compatible, AssistantProtocol::OpenAiCompatible).as_deref(),
            Some("hi")
        );
    }
}

fn response_content(value: &serde_json::Value, protocol: AssistantProtocol) -> Option<String> {
    let content = match protocol {
        AssistantProtocol::Ollama => value["message"]["content"].as_str(),
        AssistantProtocol::OpenAiCompatible => value["choices"][0]["message"]["content"].as_str(),
    }?;
    (!content.trim().is_empty()).then(|| content.to_string())
}
