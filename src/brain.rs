use crate::storage::{SavedData, format_duration};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiBackend {
    Local,
    Ollama,
    GeminiApi,
}

impl AiBackend {
    pub fn name(self) -> &'static str {
        match self {
            AiBackend::Local => "Local (Rust)",
            AiBackend::Ollama => "Ollama Local",
            AiBackend::GeminiApi => "Gemini API",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            AiBackend::Local => "local",
            AiBackend::Ollama => "ollama",
            AiBackend::GeminiApi => "gemini",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "ollama" => AiBackend::Ollama,
            "gemini" => AiBackend::GeminiApi,
            _ => AiBackend::Local,
        }
    }

    pub fn next(self) -> Self {
        match self {
            AiBackend::Local => AiBackend::Ollama,
            AiBackend::Ollama => AiBackend::GeminiApi,
            AiBackend::GeminiApi => AiBackend::Local,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AiConfig {
    pub backend: AiBackend,
    pub ollama_url: String,
    pub ollama_model: String,
    pub gemini_api_key: String,
    pub gemini_model: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            backend: AiBackend::Local,
            ollama_url: String::from("http://localhost:11434"),
            ollama_model: String::from("gemma3:1b"),
            gemini_api_key: String::new(),
            gemini_model: String::from("gemini-3.5-flash-lite"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatReply {
    pub text: String,
    pub source_tag: &'static str, // "Gemini", "Ollama", "Local"
    pub error_note: Option<String>,
}

fn config_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("daijiro-desk")
            .join("ai_config.txt")
    })
}

pub fn load_ai_config() -> AiConfig {
    let mut cfg = AiConfig::default();
    let Some(path) = config_path() else { return cfg };
    let Ok(txt) = fs::read_to_string(path) else { return cfg };
    for line in txt.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let val = v.trim();
        match k.trim() {
            "backend" => cfg.backend = AiBackend::from_key(val),
            "ollama_url" => cfg.ollama_url = val.to_string(),
            "ollama_model" => cfg.ollama_model = val.to_string(),
            "gemini_api_key" => cfg.gemini_api_key = val.to_string(),
            "gemini_model" if !val.is_empty() => cfg.gemini_model = val.to_string(),
            _ => {}
        }
    }
    cfg
}

pub fn save_ai_config(cfg: &AiConfig) {
    let Some(path) = config_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let content = format!(
        "backend={}\nollama_url={}\nollama_model={}\ngemini_api_key={}\ngemini_model={}\n",
        cfg.backend.key(),
        cfg.ollama_url.trim(),
        cfg.ollama_model.trim(),
        cfg.gemini_api_key.trim(),
        cfg.gemini_model.trim()
    );
    let _ = fs::write(path, content);
}

fn current_hour() -> u8 {
    Command::new("date")
        .arg("+%H")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(12)
}

pub fn reply_local(input: &str, saved: &SavedData, seed: usize) -> String {
    let q = input.to_lowercase();
    let (day, week, _, _) = saved.compute_metrics();
    let proj = saved
        .active_project()
        .map(|p| p.name.as_str())
        .unwrap_or("seus estudos");
    let hour = current_hour();

    if saved.is_dead() {
        return String::from(
            "Buuu... tô em modo fantasminha porque passei fome! Clique em Reviver pra gente voltar.",
        );
    }

    if q.contains("como fui") || q.contains("resumo") || q.contains("métrica") || q.contains("metrica") || q.contains("hoje") {
        return format!(
            "Hoje você focou {} ({} escrita, {} leitura, {} estudo) e {} na semana! Saldo: {}$.",
            format_duration(day.total()),
            format_duration(day.writing_secs),
            format_duration(day.reading_secs),
            format_duration(day.study_secs),
            format_duration(week.total()),
            saved.coins
        );
    }

    if q.contains("fome") || q.contains("vida") || q.contains("como você") || q.contains("como vc") || q.contains("tudo bem") {
        return if saved.hunger <= 30 {
            format!(
                "Tô com fome ({}%) e Vida {}%! Se puder me dar um petisco da mochila eu agradeço. Miau!",
                saved.hunger, saved.hp
            )
        } else {
            format!(
                "Tô ótimo! Vida {}%, Fome {}%, pronto pra focar em \"{proj}\" com você ♥",
                saved.hp, saved.hunger
            )
        };
    }

    if q.contains("cansad") || q.contains("sono") || q.contains("exaust") || q.contains("desanim") {
        return if hour < 6 || hour >= 23 {
            String::from("Já tá tarde! Faz só um bloco curtinho de 15m ou descansa bem pra render amanhã. Miau~")
        } else {
            String::from("Pausa de 5 min, água gelada e um alongamento! Depois a gente faz só 15m sem pressão ♥")
        };
    }

    if q.contains("travad") || q.contains("bloqueio") || q.contains("escrev") {
        let tips = [
            "Truque de gato escritor: escreva 3 linhas feias de propósito só pra quebrar o gelo!",
            "Não edite enquanto escreve! Solta a ideia no Apostrophe e lapida depois. Miau~",
            "Se travou, explica em voz alta pra mim o que você quer dizer nesse parágrafo!",
        ];
        return tips[seed % tips.len()].to_string();
    }

    if q.contains("física") || q.contains("fisica") || q.contains("curiosidade") {
        let facts = [
            "Gatos giram no ar sem apoio usando conservação de momento angular! Pura Física felina.",
            "Um fóton nasce no núcleo do Sol e leva milhares de anos pra sair, mas só 8m20s até a Terra!",
            "A 2ª Lei da Termodinâmica explica por que a entropia da minha mesa só aumenta!",
            "No vácuo, uma pena e um livro de Mecânica Clássica caem exatamente juntos!",
        ];
        return facts[seed % facts.len()].to_string();
    }

    if q.contains("motiva") || q.contains("procrastin") || q.contains("foco") || q.contains("preguiça") {
        return format!(
            "Bora vencer a inércia juntos! Abre \"{proj}\" por só 10 minutinhos — eu vou junto com você! Miau!"
        );
    }

    if q.contains("oi") || q.contains("olá") || q.contains("ola") || q.contains("bom dia") || q.contains("boa tarde") || q.contains("boa noite") {
        let greet = if hour < 12 {
            "Bom dia"
        } else if hour < 18 {
            "Boa tarde"
        } else {
            "Boa noite"
        };
        return format!("{greet}! Miau~ Pronto pra avançar em \"{proj}\"?");
    }

    let fallbacks = [
        format!("Miau~ Tava pensando em \"{proj}\". Quer puxar um Pomodoro agora?"),
        format!("Tô te ouvindo da minha mesinha! Hoje já foram {} de foco.", format_duration(day.total())),
        String::from("Prrr... pergunta 'como fui hoje?', 'me motiva' ou 'curiosidade de física'!"),
    ];
    fallbacks[seed % fallbacks.len()].clone()
}

/// Dispara resposta assíncrona com memória das últimas mensagens e diagnóstico claro caso a API falhe.
pub fn spawn_chat_reply(
    user_msg: String,
    recent_history: Vec<(String, String)>,
    saved: SavedData,
    cfg: AiConfig,
    seed: usize,
    out_slot: Arc<Mutex<Option<ChatReply>>>,
) {
    thread::spawn(move || {
        let result = match cfg.backend {
            AiBackend::Local => ChatReply {
                text: reply_local(&user_msg, &saved, seed),
                source_tag: "Local",
                error_note: None,
            },
            AiBackend::Ollama => match call_ollama(&user_msg, &recent_history, &saved, &cfg) {
                Ok(text) => ChatReply {
                    text,
                    source_tag: "Ollama",
                    error_note: None,
                },
                Err(err) => ChatReply {
                    text: reply_local(&user_msg, &saved, seed),
                    source_tag: "Local (fallback)",
                    error_note: Some(err),
                },
            },
            AiBackend::GeminiApi => match call_gemini(&user_msg, &recent_history, &saved, &cfg) {
                Ok(text) => ChatReply {
                    text,
                    source_tag: "Gemini",
                    error_note: None,
                },
                Err(err) => ChatReply {
                    text: reply_local(&user_msg, &saved, seed),
                    source_tag: "Local (fallback)",
                    error_note: Some(err),
                },
            },
        };

        if let Ok(mut guard) = out_slot.lock() {
            *guard = Some(result);
        }
    });
}

fn build_system_prompt(saved: &SavedData, recent_history: &[(String, String)]) -> String {
    let (day, week, _, _) = saved.compute_metrics();
    let proj = saved
        .active_project()
        .map(|p| p.name.as_str())
        .unwrap_or("Estudos");

    let mut ctx = format!(
        "Você é o Daijiro, um gatinho frajola de mesa em pixel art que acompanha o usuário enquanto ele escreve, lê e estuda Física. \
         Responda SEMPRE em português do Brasil, de forma natural, calorosa, levemente bem-humorada e em no máximo 2 ou 3 frases curtas. \
         Estado real do app: Vida {}%, Fome {}%, Moedas {}$, Projeto atual: \"{}\", Foco hoje: {} (Escrita {}, Leitura {}, Estudo {}), Foco na semana: {}.",
        saved.hp,
        saved.hunger,
        saved.coins,
        proj,
        format_duration(day.total()),
        format_duration(day.writing_secs),
        format_duration(day.reading_secs),
        format_duration(day.study_secs),
        format_duration(week.total()),
    );

    if !recent_history.is_empty() {
        ctx.push_str("\nHistórico recente da conversa:\n");
        for (who, msg) in recent_history.iter().rev().take(4).rev() {
            ctx.push_str(&format!("{who}: {msg}\n"));
        }
    }
    ctx
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str(" "),
            c => out.push(c),
        }
    }
    out
}

fn extract_json_string_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let mut chars = after_colon[1..].chars();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => result.push(' '),
                Some('"') => result.push('"'),
                Some('\\') => result.push('\\'),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(code) {
                            result.push(ch);
                        }
                    }
                }
                Some(other) => result.push(other),
                None => break,
            }
        } else if c == '"' {
            return Some(result.trim().to_string());
        } else {
            result.push(c);
        }
    }
    None
}

fn call_ollama(
    user_msg: &str,
    recent_history: &[(String, String)],
    saved: &SavedData,
    cfg: &AiConfig,
) -> Result<String, String> {
    let url = format!("{}/api/generate", cfg.ollama_url.trim_end_matches('/'));
    let sys = build_system_prompt(saved, recent_history);
    let payload = format!(
        "{{\"model\":\"{}\",\"system\":\"{}\",\"prompt\":\"{}\",\"stream\":false}}",
        json_escape(&cfg.ollama_model),
        json_escape(&sys),
        json_escape(user_msg)
    );
    let out = Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "15",
            "-X",
            "POST",
            &url,
            "-H",
            "Content-Type: application/json",
            "-d",
            &payload,
        ])
        .output()
        .map_err(|e| format!("Erro ao chamar curl: {e}"))?;

    let body = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        return Err(String::from("Ollama offline ou inacessível."));
    }
    extract_json_string_field(&body, "response")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            extract_json_string_field(&body, "error")
                .unwrap_or_else(|| String::from("Resposta inválida do Ollama."))
        })
}

fn call_gemini_model(
    model: &str,
    key: &str,
    full_prompt: &str,
) -> Result<String, String> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    );
    let payload = format!(
        "{{\"contents\":[{{\"parts\":[{{\"text\":\"{}\"}}]}}]}}",
        json_escape(full_prompt)
    );
    let out = Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "15",
            "-X",
            "POST",
            &url,
            "-H",
            "Content-Type: application/json",
            "-H",
            &format!("x-goog-api-key: {key}"),
            "-d",
            &payload,
        ])
        .output()
        .map_err(|e| format!("Erro ao executar curl: {e}"))?;

    let body = String::from_utf8_lossy(&out.stdout).to_string();
    if let Some(reply) = extract_json_string_field(&body, "text").filter(|s| !s.is_empty()) {
        return Ok(reply);
    }
    let err_msg = extract_json_string_field(&body, "message")
        .unwrap_or_else(|| String::from("Falha na resposta da API do Gemini."));
    Err(format!("{model}: {err_msg}"))
}

fn call_gemini(
    user_msg: &str,
    recent_history: &[(String, String)],
    saved: &SavedData,
    cfg: &AiConfig,
) -> Result<String, String> {
    let key = cfg.gemini_api_key.trim();
    if key.is_empty() {
        return Err(String::from("API Key do Gemini está vazia."));
    }

    let full_prompt = format!(
        "{}\n\nMensagem do usuário: {}",
        build_system_prompt(saved, recent_history),
        user_msg
    );

    // Tenta primeiro o modelo configurado, depois modelos ativos do free tier como fallback automático
    let configured = cfg.gemini_model.trim();
    let mut models: Vec<&str> = Vec::new();
    if !configured.is_empty() {
        models.push(configured);
    }
    for fallback in ["gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-2.5-flash-lite"] {
        if !models.contains(&fallback) {
            models.push(fallback);
        }
    }

    let mut last_err = String::from("Nenhum modelo respondeu.");
    for m in models {
        match call_gemini_model(m, key, &full_prompt) {
            Ok(reply) => return Ok(reply),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}
