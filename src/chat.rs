//! The AI chat window: a raw conversation with the local model.
//!
//! It is deliberately separate from the site builder in `ai.rs`: nothing here
//! writes files on its own. The person's messages and the model's replies stay
//! in the window until they press "Insert into editor" or copy one.
//!
//! Requests run on a background thread and stream their pieces back, so a
//! 32k pre-fill never freezes the workspace and the person can watch the
//! model think and type.

use std::sync::mpsc::Receiver;

use eframe::egui::{
    self, Align, Color32, Context, FontId, Id, Layout, Margin, Pos2, RichText, ScrollArea,
    TextEdit, Vec2,
};

use crate::App;
use crate::stream::{self, StreamEvent, StreamRequest};
use crate::theme;

#[derive(Clone)]
pub struct ChatMessage {
    /// 0 = the person, 1 = the model, 2 = a problem notice.
    pub role: u8,
    pub text: String,
    /// The reasoning the model wrote before its answer, when it offered any.
    pub thinking: String,
    /// Seconds the reply took, shown in the small print under a reply.
    pub took: Option<u64>,
}

pub struct ChatState {
    pub open: bool,
    pub messages: Vec<ChatMessage>,
    pub input: String,
    /// Attach the open file and the selected element to each question.
    pub attach: bool,
    pub pending: Option<Receiver<StreamEvent>>,
    pub started: Option<std::time::Instant>,
    pub last_endpoint: String,
    /// The reasoning and the answer as they arrive, before the reply is
    /// finished and added to the conversation.
    pub live_think: String,
    pub live_text: String,
    pub connected: bool,
    /// 0 waiting for the first token, 1 thinking, 2 writing.
    pub phase: u8,
}

impl Default for ChatState {
    fn default() -> Self {
        Self {
            open: false,
            messages: Vec::new(),
            input: String::new(),
            attach: true,
            pending: None,
            started: None,
            last_endpoint: String::new(),
            live_think: String::new(),
            live_text: String::new(),
            connected: false,
            phase: 0,
        }
    }
}

const MAX_CONTEXT: usize = 12_000;

impl App {
    /// The endpoint the chat will use: the remote API only when that provider
    /// is selected, otherwise the local Ollama server.
    fn chat_endpoint(&self) -> String {
        if self.ai.provider == 2 {
            format!(
                "{}/chat/completions  ·  {}",
                self.ai.remote_base.trim_end_matches('/'),
                self.ai.remote_model
            )
        } else {
            format!(
                "{}/api/chat  ·  {}",
                self.ai.ollama_host.trim_end_matches('/'),
                self.ai.ollama_model
            )
        }
    }

    /// A compact system prompt: where the person is and what they selected.
    fn chat_context(&self) -> String {
        let mut out = String::from(
            "You are the assistant inside WebCraft, a visual HTML/CSS editor. \
             Answer the question directly. When you write markup, CSS or JavaScript, \
             put it in a single fenced block so it can be inserted into the page. \
             Keep prose short.",
        );
        match self.tabs.get(self.active) {
            Some(tab) => {
                out.push_str(&format!("\n\nOpen file: {}", tab.path.display()));
                if let Some(id) = self.selected {
                    if let Some(node) = self.dom.get(id) {
                        out.push_str(&format!("Selected element: <{}>", node.tag));
                        if let Some(class) = crate::attr(node, "class") {
                            out.push_str(&format!(" class=\"{class}\""));
                        }
                        if let Some(id_attr) = crate::attr(node, "id") {
                            out.push_str(&format!(" id=\"{id_attr}\""));
                        }
                        out.push('.');
                    }
                }
                let mut body = tab.text.clone();
                if body.len() > MAX_CONTEXT {
                    body.truncate(MAX_CONTEXT);
                    out.push_str("\n\n(The file is longer; only its beginning is attached.)");
                }
                out.push_str("\n\n```\n");
                out.push_str(&body);
                out.push_str("\n```\n");
            }
            None => out.push_str("\n\nNo document is open."),
        }
        out
    }

    /// Send the typed question. The history is sent with it, so follow-up
    /// questions stay in context.
    pub fn chat_send(&mut self) {
        if self.chat.pending.is_some() {
            return;
        }
        let prompt = self.chat.input.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        self.chat.messages.push(ChatMessage {
            role: 0,
            text: prompt,
            thinking: String::new(),
            took: None,
        });
        self.chat.input.clear();

        let context = if self.chat.attach {
            Some(self.chat_context())
        } else {
            None
        };

        let mut wire: Vec<serde_json::Value> = Vec::new();
        if let Some(context) = context {
            wire.push(serde_json::json!({ "role": "system", "content": context }));
        }
        let start = self.chat.messages.len().saturating_sub(24);
        for message in &self.chat.messages[start..] {
            let role = match message.role {
                0 => "user",
                1 => "assistant",
                _ => continue,
            };
            wire.push(serde_json::json!({ "role": role, "content": message.text }));
        }

        let provider = if self.ai.provider == 2 { 2 } else { 1 };
        let (base, model, key, url_label) = if provider == 2 {
            (
                self.ai.remote_base.trim_end_matches('/').to_string(),
                self.ai.remote_model.clone(),
                self.ai.remote_key.clone(),
                format!(
                    "{}/chat/completions",
                    self.ai.remote_base.trim_end_matches('/')
                ),
            )
        } else {
            (
                self.ai.ollama_host.trim_end_matches('/').to_string(),
                self.ai.ollama_model.clone(),
                String::new(),
                format!("{}/api/chat", self.ai.ollama_host.trim_end_matches('/')),
            )
        };
        self.chat.last_endpoint = format!("{url_label}  ·  {model}");

        let request = StreamRequest {
            provider,
            base,
            model,
            key,
            messages: wire,
            think: self.ai.think,
            timeout: std::time::Duration::from_secs(self.ai.timeout_secs),
        };
        self.chat.live_think.clear();
        self.chat.live_text.clear();
        self.chat.connected = false;
        self.chat.phase = 0;
        self.chat.pending = Some(stream::start(request));
        self.chat.started = Some(std::time::Instant::now());
    }

    /// Advance the chat: collect a finished reply without blocking the frame.
    pub fn chat_poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.chat.pending else {
            return;
        };
        // Collect everything that arrived this frame before touching state.
        let mut events = Vec::new();
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(event) => events.push(event),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }

        let mut finished: Option<Result<(), String>> = None;
        for event in events {
            match event {
                StreamEvent::Connected => {
                    self.chat.connected = true;
                    self.chat.phase = 0;
                }
                StreamEvent::Think(text) => {
                    self.chat.live_think.push_str(&text);
                    self.chat.phase = 1;
                }
                StreamEvent::Text(text) => {
                    self.chat.live_text.push_str(&text);
                    self.chat.phase = 2;
                }
                StreamEvent::Done => {
                    finished = Some(Ok(()));
                    break;
                }
                StreamEvent::Error(message) => {
                    finished = Some(Err(message));
                    break;
                }
            }
        }
        if disconnected && finished.is_none() {
            finished = Some(Err("The request thread ended without a reply.".into()));
        }

        if let Some(result) = finished {
            let took = self.chat.started.map(|s| s.elapsed().as_secs());
            let thinking = std::mem::take(&mut self.chat.live_think);
            let text = std::mem::take(&mut self.chat.live_text);
            self.chat.pending = None;
            self.chat.started = None;
            self.chat.connected = false;
            self.chat.phase = 0;
            match result {
                Ok(()) if !text.trim().is_empty() => {
                    self.chat.messages.push(ChatMessage {
                        role: 1,
                        text,
                        thinking,
                        took,
                    });
                }
                Ok(()) if !thinking.trim().is_empty() => {
                    self.chat.messages.push(ChatMessage {
                        role: 2,
                        text: "The model wrote its thinking but no answer. Try asking again."
                            .into(),
                        thinking: String::new(),
                        took,
                    });
                }
                Ok(()) => {
                    self.chat.messages.push(ChatMessage {
                        role: 2,
                        text: "The model finished without writing anything. It may still be loading; try again in a moment."
                            .into(),
                        thinking: String::new(),
                        took,
                    });
                }
                Err(message) => {
                    if !text.trim().is_empty() {
                        // Keep what did arrive, then explain the stop.
                        self.chat.messages.push(ChatMessage {
                            role: 1,
                            text,
                            thinking,
                            took,
                        });
                    }
                    self.chat.messages.push(ChatMessage {
                        role: 2,
                        text: message,
                        thinking: String::new(),
                        took: None,
                    });
                }
            }
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    /// Draw the floating chat window. Nothing is requested until Send.
    pub fn chat_window(&mut self, ctx: &Context) {
        if !self.chat.open {
            return;
        }
        let mut open = self.chat.open;
        let mut send = false;
        let mut stop = false;
        let mut clear = false;
        let mut copy: Option<String> = None;
        let mut insert: Option<String> = None;
        let endpoint = self.chat_endpoint();
        let pending_secs = self.chat.started.map(|s| s.elapsed().as_secs());
        // Chat runs on Ollama unless the remote API is selected, so its model
        // drop down follows that choice.
        let chat_provider = if self.ai.provider == 2 { 2 } else { 1 };
        self.ai.ensure_models_for(chat_provider);

        egui::Window::new("AI Chat")
            .id(Id::new("dw_ai_chat"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(460.0, 620.0))
            .default_pos(Pos2::new(460.0, 120.0))
            .min_width(340.0)
            .min_height(320.0)
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .fill(theme::CHROME)
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.horizontal(|ui| {
                    let dot = if self.chat.pending.is_some() {
                        Color32::from_rgb(0xd8, 0xb4, 0x5d)
                    } else {
                        Color32::from_rgb(0x63, 0xc2, 0x55)
                    };
                    ui.label(RichText::new("●").size(9.0).color(dot));
                    ui.label(
                        RichText::new(&endpoint)
                            .size(8.5)
                            .color(theme::TEXT_FAINT),
                    );
                });
                if crate::dialogs::model_picker(ui, &mut self.ai, chat_provider, "chat") {
                    self.ai.save(&crate::config_dir());
                }
                ui.horizontal(|ui| {
                    if crate::dialogs::wait_picker(ui, &mut self.ai, "chat") {
                        self.ai.save(&crate::config_dir());
                    }
                    if crate::dialogs::thinking_toggle(ui, &mut self.ai) {
                        self.ai.save(&crate::config_dir());
                    }
                });
                ui.label(
                    RichText::new("Raw chat with your local model — its thinking and reply appear as they are written, and nothing changes until you insert a reply.")
                        .size(8.5)
                        .color(theme::TEXT_FAINT),
                );
                ui.add_space(4.0);
                ui.separator();

                let body_h = (ui.available_height() - 130.0).max(150.0);
                ScrollArea::vertical()
                    .id_salt("dw_ai_chat_scroll")
                    .max_height(body_h)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.chat.messages.is_empty() {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Ask anything about this page. Turn on “Attach current file” to send the open document and the selected element with each question.")
                                    .size(10.0)
                                    .color(theme::TEXT_FAINT),
                            );
                        }
                        for index in 0..self.chat.messages.len() {
                            let (role, text, thinking, took) = {
                                let m = &self.chat.messages[index];
                                (m.role, m.text.clone(), m.thinking.clone(), m.took)
                            };
                            let (name, color) = match role {
                                0 => ("YOU", Color32::from_rgb(0x9d, 0xcf, 0x94)),
                                1 => ("MODEL", Color32::from_rgb(0x8a, 0xb4, 0xd8)),
                                _ => ("PROBLEM", Color32::from_rgb(0xd8, 0x6a, 0x5a)),
                            };
                            ui.add_space(4.0);
                            ui.label(RichText::new(name).size(8.5).strong().color(color));
                            if !thinking.is_empty() {
                                stream_thinking(ui, &thinking, &format!("chat-think-{index}"), false);
                            }
                            let fill = match role {
                                0 => theme::PANEL_ALT,
                                1 => theme::PANEL,
                                _ => Color32::from_rgb(0x3a, 0x25, 0x23),
                            };
                            egui::Frame::NONE
                                .fill(fill)
                                .inner_margin(Margin::symmetric(8, 6))
                                .corner_radius(3.0)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&text)
                                                .size(10.5)
                                                .color(if role == 2 {
                                                    Color32::from_rgb(0xe8, 0xb0, 0xa4)
                                                } else {
                                                    theme::TEXT
                                                }),
                                        )
                                        .wrap(),
                                    );
                                });
                            if role == 1 {
                                ui.horizontal(|ui| {
                                    if let Some(secs) = took {
                                        ui.label(
                                            RichText::new(format!("{secs} s"))
                                                .size(8.5)
                                                .color(theme::TEXT_FAINT),
                                        );
                                    }
                                    if ui
                                        .add(egui::Button::new(RichText::new("Copy").size(9.0)).frame(false))
                                        .clicked()
                                    {
                                        copy = Some(text.clone());
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Insert into editor").size(9.0),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text("Insert the reply at the code cursor")
                                        .clicked()
                                    {
                                        insert = Some(text.clone());
                                    }
                                });
                            }
                        }
                        if let Some(secs) = pending_secs {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("MODEL")
                                    .size(8.5)
                                    .strong()
                                    .color(Color32::from_rgb(0x8a, 0xb4, 0xd8)),
                            );
                            if self.chat.live_think.is_empty() && self.chat.live_text.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    let state = if self.chat.connected {
                                        "Connected — waiting for the first token…"
                                    } else {
                                        "Sending the question…"
                                    };
                                    ui.label(
                                        RichText::new(format!("{state} {secs} s"))
                                            .size(10.0)
                                            .color(theme::TEXT_DIM),
                                    );
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "It may load the model before answering. The wait limit is {} of silence, and the window stays usable.",
                                        crate::ai::wait_words(self.ai.timeout_secs)
                                    ))
                                    .size(8.5)
                                    .color(theme::TEXT_FAINT),
                                );
                                if secs >= 45 {
                                    ui.label(
                                        RichText::new("Large local models can spend minutes reading the page before the first word.")
                                            .size(8.5)
                                            .color(theme::TEXT_FAINT),
                                    );
                                }
                            } else {
                                if !self.chat.live_think.is_empty() {
                                    stream_thinking(ui, &self.chat.live_think, "chat-think-live", true);
                                }
                                if !self.chat.live_text.is_empty() {
                                    egui::Frame::NONE
                                        .fill(theme::PANEL)
                                        .inner_margin(Margin::symmetric(8, 6))
                                        .corner_radius(3.0)
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "{} |",
                                                        self.chat.live_text
                                                    ))
                                                    .size(10.5)
                                                    .color(theme::TEXT),
                                                )
                                                .wrap(),
                                            );
                                        });
                                }
                                let phase = match self.chat.phase {
                                    1 => "Thinking",
                                    2 => "Writing",
                                    _ => "Starting",
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{phase}… {secs} s · {} characters · {} of silence allowed",
                                        self.chat.live_text.chars().count()
                                            + self.chat.live_think.chars().count(),
                                        crate::ai::wait_words(self.ai.timeout_secs)
                                    ))
                                    .size(8.5)
                                    .color(theme::TEXT_FAINT),
                                );
                            }
                        }
                    });

                ui.separator();
                let input = ui.add(
                    TextEdit::multiline(&mut self.chat.input)
                        .hint_text("Ask the model…")
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(11.0))
                        .margin(Margin::symmetric(6, 4)),
                );
                let send_with_keys = input.has_focus()
                    && ui.input(|i| {
                        i.modifiers.command && i.key_pressed(egui::Key::Enter)
                    });
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut self.chat.attach,
                        RichText::new("Attach current file").size(9.5),
                    )
                    .on_hover_text(
                        "Sends the open document and the selected element as context",
                    );
                    ui.label(
                        RichText::new("Ctrl+Enter sends")
                            .size(8.5)
                            .color(theme::TEXT_FAINT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                self.chat.pending.is_none() && !self.chat.input.trim().is_empty(),
                                egui::Button::new(RichText::new("Send").strong().size(10.5)),
                            )
                            .clicked()
                            || (send_with_keys && self.chat.pending.is_none())
                        {
                            send = true;
                        }
                        if self.chat.pending.is_some() {
                            if ui
                                .button(RichText::new("Stop waiting").size(10.0))
                                .on_hover_text("Ignore the reply when it arrives")
                                .clicked()
                            {
                                stop = true;
                            }
                        }
                        if ui
                            .add(egui::Button::new(RichText::new("Clear Chat").size(10.0)).frame(false))
                            .clicked()
                        {
                            clear = true;
                        }
                    });
                });
            });
        self.chat.open = open;
        if clear {
            self.chat.messages.clear();
        }
        if stop {
            let thinking = std::mem::take(&mut self.chat.live_think);
            let text = std::mem::take(&mut self.chat.live_text);
            self.chat.pending = None;
            self.chat.started = None;
            self.chat.connected = false;
            self.chat.phase = 0;
            if !text.trim().is_empty() {
                self.chat.messages.push(ChatMessage {
                    role: 1,
                    text,
                    thinking,
                    took: None,
                });
            }
            self.chat.messages.push(ChatMessage {
                role: 2,
                text: "Stopped reading. The server may keep generating; the rest is discarded."
                    .into(),
                thinking: String::new(),
                took: None,
            });
        }
        if send {
            self.chat_send();
        }
        if let Some(text) = copy {
            ctx.copy_text(text);
            self.toast("Reply copied");
        }
        if let Some(text) = insert {
            self.insert_editor_text(&text);
        }
    }
}

/// A model's reasoning, folded away once the answer is finished and open
/// with a live cursor while it is still being written.
fn stream_thinking(ui: &mut egui::Ui, text: &str, id: &str, live: bool) {
    egui::CollapsingHeader::new(
        RichText::new(if live { "Thinking (live)" } else { "Thinking" })
            .size(9.0)
            .color(theme::TEXT_DIM),
    )
    .id_salt(id)
    .default_open(live)
    .show(ui, |ui| {
        egui::Frame::NONE
            .fill(theme::PANEL_ALT)
            .inner_margin(Margin::symmetric(8, 5))
            .corner_radius(3.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::vertical()
                    .id_salt((id, "scroll"))
                    .max_height(if live { 130.0 } else { 220.0 })
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(text)
                                    .monospace()
                                    .size(9.0)
                                    .color(theme::TEXT_DIM),
                            )
                            .wrap(),
                        );
                    });
            });
    });
}

/// Small helper for tests and future panels: the role label of a message.
pub fn role_label(role: u8) -> &'static str {
    match role {
        0 => "You",
        1 => "Model",
        _ => "Problem",
    }
}

#[cfg(test)]
mod tests {
    use super::role_label;

    #[test]
    fn roles_are_named() {
        assert_eq!(role_label(0), "You");
        assert_eq!(role_label(1), "Model");
        assert_eq!(role_label(9), "Problem");
    }
}
