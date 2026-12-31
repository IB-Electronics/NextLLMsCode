use super::*;
// The rendering harness only uses synthetic input and never connects to a provider.
impl Desktop {
    pub fn capture(&mut self, ctx: &Context) {
        let frame = ctx.cumulative_frame_nr();
        if frame == 0 {
            self.prefs.theme = "dark".into();
            self.prefs.language = "en".into();
            self.prefs.snow_theme = false;
        }
        for event in ctx.input(|i| i.events.clone()) {
            if let Event::Screenshot { image, .. } = event {
                let pixels = image
                    .pixels
                    .iter()
                    .flat_map(|p| p.to_array())
                    .collect::<Vec<_>>();
                let name = if self.owner.is_empty() {
                    "onboard"
                } else if self.editor.open {
                    "editor"
                } else if self.prefs.theme == "light" {
                    "light"
                } else if self.prefs.snow_theme {
                    "snow"
                } else if self.dialog == Dialog::Details {
                    "details"
                } else if self.dialog == Dialog::Project {
                    "project"
                } else if self.dialog == Dialog::Search {
                    "search"
                } else if self.dialog != Dialog::None {
                    match self.settings_tab {
                        1 => "provider",
                        3 => "skills",
                        4 => "usage",
                        5 => "system",
                        _ => "settings",
                    }
                } else if self.id.is_empty() {
                    "empty"
                } else {
                    "chat"
                };
                image::save_buffer(
                    std::env::temp_dir().join(format!("nlc-rust-{name}.png")),
                    &pixels,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                match name {
                    "onboard" => {
                        self.owner = "demo".into();
                        self.session = json!({"codeAccess":true,"models":[{"id":"demo","name":"GPT-6 Luna","reasoning":{"efforts":["low","medium"]}}],"user":{"displayName":"Alex Morgan"}});
                        self.model = "demo".into();
                        self.effort = "medium".into();
                        self.projects = vec![Project {
                            id: "orbit".into(),
                            name: "Orbit".into(),
                        }];
                        self.project.clear();
                        self.permission = 1;
                        self.chats = vec![json!({"id":"chat","title":"Mein Chat"})];
                        self.focus = true;
                    }
                    "empty" => {
                        self.id = "chat".into();
                        self.permission = 1;
                        self.messages = vec![
                            json!({"role":"user","content":"Build a landing page for Orbit, a field guide to the night sky. Use warm colors and a big setting sun."}),
                            json!({"role":"assistant","content":"I built the page in **index.html**. The sky and mountains are drawn entirely in CSS.\n\n- The sun scales with the viewport.\n- The layout adapts to narrow screens.\n- The page works without external assets.\n\nYou can adjust the sunset colors in **sky.css**."}),
                        ];
                    }
                    "chat" => {
                        self.dialog = Dialog::Details;
                        self.selection = json!({
                            "model": "qwen3-vl:8b-instruct",
                            "requestedModel": "qwen3-vl:8b-instruct",
                            "provider": "Ollama",
                            "localGateway": true,
                            "apiFormat": "openai",
                            "endpoint": "http://localhost:11434/v1/chat/completions",
                            "transport": "Stream (SSE)",
                            "effort": "medium",
                            "finishReason": "stop",
                            "responseId": "chatcmpl-DEMO123456",
                            "systemFingerprint": "fp_ollama",
                            "durationMs": 2480,
                            "ttftMs": 340,
                            "generationMs": 2140,
                            "promptEvalMs": 210,
                            "promptTokensPerSec": 514.3,
                            "outputTokensPerSec": 57.9,
                            "msPerToken": 17.3,
                            "inputTokens": 108,
                            "cachedTokens": 32,
                            "outputTokens": 124,
                            "totalTokens": 232,
                            "chunks": 124,
                            "outputChars": 612,
                            "outputWords": 98,
                            "outputLines": 12,
                            "retries": 0,
                            "_createdAt": 1798713875000u64
                        });
                    }
                    "details" => {
                        self.dialog = Dialog::Project;
                        self.editing_project.clear();
                        self.field = "Orbit".into();
                    }
                    "project" => {
                        self.dialog = Dialog::Search;
                        self.filter.clear();
                        self.search_index = 0;
                    }
                    "search" => {
                        self.dialog = Dialog::None;
                        self.id.clear();
                        self.messages.clear();
                        self.prefs.snow_theme = true;
                    }
                    "snow" => {
                        self.prefs.snow_theme = false;
                        self.settings(0)
                    }
                    "settings" => {
                        self.session["user"]["preferences"] = json!({"workspaceHue":"orange"});
                        self.session["user"]["plan"] = json!("Pro");
                        self.quota = json!({"creditsLimit":4000,"creditsRemaining":2770});
                        self.settings(1);
                        self.provider = "local".into();
                        self.config.url = "http://localhost:11434".into();
                        self.config.model = "qwen3:8b".into();
                        self.config.auth_method = "none".into();
                        self.config.discover = true;
                        self.discovered = vec!["qwen3:8b".into(), "gemma3:4b".into()];
                    }
                    "provider" => {
                        self.settings(3);
                        self.skills = vec![
                            json!({
                                "id":"security-audit",
                                "name":"security-audit",
                                "enabled":true,
                                "version":"1.2.0",
                                "author":"NextLLMs",
                                "authorLink":"https://nextllms.de",
                                "authorEmail":"hello@nextllms.de",
                                "description":"Security guidance and vulnerability review for codebases, APIs, services, and CLI tools."
                            }),
                            json!({
                                "id":"docs-writer",
                                "name":"docs-writer",
                                "enabled":false,
                                "version":"0.9.0",
                                "author":"Ali",
                                "description":"Draft and review project documentation cleanly."
                            }),
                        ];
                        self.skill_updates = json!({
                            "security-audit": { "available": true, "latest": "1.3.0" }
                        });
                    }
                    "skills" => {
                        self.session["localGateway"] = json!(true);
                        self.session["accountUser"] = json!({"id":"acc","displayName":"Alex Morgan","plan":"Pro"});
                        self.gateway_stats = json!({
                            "chats": 12,
                            "replies": 84,
                            "inputTokens": 28450,
                            "outputTokens": 19230,
                            "totalTokens": 47680,
                            "avgTokensPerSec": 58.4,
                            "provider": "Ollama",
                            "model": "qwen3-vl:8b-instruct",
                            "endpoint": "http://localhost:11434"
                        });
                        self.settings(4);
                    }
                    "usage" => self.settings(5),
                    "system" => {
                        self.dialog = Dialog::None;
                        self.editor.open = true;
                    }
                    "editor" => {
                        self.editor.open = false;
                        self.prefs.theme = "light".into();
                        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(720., 660.)));
                    }
                    _ => {
                        self.quit = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
        }
        if frame % 15 == 7 {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()))
        }
        ctx.request_repaint_after(Duration::from_millis(32));
    }
}
