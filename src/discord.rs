use ed25519_dalek::{Signature, Verifier, VerifyingKey, PUBLIC_KEY_LENGTH, SIGNATURE_LENGTH};
use serde::Deserialize;
use worker::wasm_bindgen::JsValue;
use worker::{Fetch, Headers, Method, Request, RequestInit};

const DISCORD_USER_AGENT: &str = "DiscordBot (https://github.com/pmr-bot, 0.1.0)";

#[derive(Debug, Clone, Deserialize)]
pub struct DiscordInteraction {
    #[serde(rename = "type")]
    pub kind: u8,
    pub application_id: Option<String>,
    pub token: Option<String>,
    pub guild_id: Option<String>,
    pub member: Option<InteractionMember>,
    pub data: Option<CommandData>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InteractionMember {
    #[serde(default)]
    pub roles: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CommandData {
    pub name: String,
    #[serde(default)]
    pub options: Vec<CommandOption>,
}

impl CommandData {
    pub fn get_string_option(&self, name: &str) -> Option<String> {
        self.options.iter().find(|o| o.name == name).and_then(|o| {
            o.value.as_ref().and_then(|v| match v {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                serde_json::Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CommandOption {
    pub name: String,
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscordRole {
    pub id: String,
    pub name: String,
}

/// Verify Discord's `X-Signature-Ed25519` header against `timestamp + body`.
pub fn verify_discord_signature(
    public_key_hex: &str,
    signature_hex: &str,
    timestamp: &str,
    body: &[u8],
) -> bool {
    let Ok(pk_vec) = hex::decode(public_key_hex.trim()) else {
        return false;
    };
    let Ok(sig_vec) = hex::decode(signature_hex.trim()) else {
        return false;
    };
    let Ok(pk_bytes): Result<[u8; PUBLIC_KEY_LENGTH], _> = pk_vec.try_into() else {
        return false;
    };
    let Ok(sig_bytes): Result<[u8; SIGNATURE_LENGTH], _> = sig_vec.try_into() else {
        return false;
    };

    let Ok(verifying_key) = VerifyingKey::from_bytes(&pk_bytes) else {
        return false;
    };
    let sig = Signature::from_bytes(&sig_bytes);

    let mut msg = Vec::with_capacity(timestamp.len() + body.len());
    msg.extend_from_slice(timestamp.as_bytes());
    msg.extend_from_slice(body);

    verifying_key.verify(&msg, &sig).is_ok()
}

/// Split a Discord message into chunks of at most `max_chars` characters,
/// preferring newline boundaries.
pub fn split_discord_message(text: &str, max_chars: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    if max_chars == 0 || text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;

    for line in text.split_inclusive('\n') {
        let line_len = line.chars().count();
        if line_len > max_chars {
            if !current.is_empty() {
                chunks.push(current);
                current = String::new();
                current_len = 0;
            }
            let mut piece = String::new();
            let mut piece_len = 0usize;
            for ch in line.chars() {
                piece.push(ch);
                piece_len += 1;
                if piece_len >= max_chars {
                    chunks.push(piece);
                    piece = String::new();
                    piece_len = 0;
                }
            }
            if !piece.is_empty() {
                current = piece;
                current_len = piece_len;
            }
            continue;
        }

        if current_len + line_len > max_chars && !current.is_empty() {
            chunks.push(current);
            current = String::new();
            current_len = 0;
        }
        current.push_str(line);
        current_len += line_len;
    }

    if !current.is_empty() {
        chunks.push(current);
    }

    chunks
}

async fn discord_request(
    method: Method,
    url: &str,
    bot_token: Option<&str>,
    json_body: Option<&serde_json::Value>,
) -> Result<(u16, String), String> {
    let headers = Headers::new();
    headers
        .set("User-Agent", DISCORD_USER_AGENT)
        .map_err(|e| format!("Header error: {e:?}"))?;
    if let Some(token) = bot_token {
        headers
            .set("Authorization", &format!("Bot {token}"))
            .map_err(|e| format!("Header error: {e:?}"))?;
    }

    let mut init = RequestInit::new();
    init.with_method(method);

    if let Some(body) = json_body {
        headers
            .set("Content-Type", "application/json")
            .map_err(|e| format!("Header error: {e:?}"))?;
        let serialized =
            serde_json::to_string(body).map_err(|e| format!("JSON serialize error: {e}"))?;
        init.with_body(Some(JsValue::from_str(&serialized)));
    }

    init.with_headers(headers);

    let req = Request::new_with_init(url, &init)
        .map_err(|e| format!("Discord request build error: {e:?}"))?;
    let mut resp = Fetch::Request(req)
        .send()
        .await
        .map_err(|e| format!("Discord fetch error: {e:?}"))?;

    let status = resp.status_code();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Discord response read error: {e:?}"))?;

    Ok((status, text))
}

pub async fn fetch_guild_roles(bot_token: &str, guild_id: &str) -> Result<Vec<DiscordRole>, String> {
    let url = format!("https://discord.com/api/v10/guilds/{guild_id}/roles");
    let (status, text) = discord_request(Method::Get, &url, Some(bot_token), None).await?;
    if !(200..=299).contains(&status) {
        return Err(format!("HTTP {status}: {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("Roles JSON parse error: {e}"))
}

pub async fn edit_deferred_response(
    app_id: &str,
    interaction_token: &str,
    content: &str,
) -> Result<(), String> {
    let chunks = split_discord_message(content, 1900);
    let first = chunks.first().map(String::as_str).unwrap_or("");

    let patch_url = format!(
        "https://discord.com/api/v10/webhooks/{app_id}/{interaction_token}/messages/@original"
    );
    let body = serde_json::json!({ "content": first });
    let (status, text) = discord_request(Method::Patch, &patch_url, None, Some(&body)).await?;
    if !(200..=299).contains(&status) {
        return Err(format!("Webhook PATCH error ({status}): {text}"));
    }

    if chunks.len() > 1 {
        let followup_url =
            format!("https://discord.com/api/v10/webhooks/{app_id}/{interaction_token}");
        for chunk in chunks.iter().skip(1) {
            let payload = serde_json::json!({ "content": chunk });
            let (f_status, f_text) =
                discord_request(Method::Post, &followup_url, None, Some(&payload)).await?;
            if !(200..=299).contains(&f_status) {
                return Err(format!("Webhook followup error ({f_status}): {f_text}"));
            }
        }
    }

    Ok(())
}

pub async fn send_channel_message(
    bot_token: &str,
    channel_id: &str,
    content: &str,
) -> Result<(), String> {
    let url = format!("https://discord.com/api/v10/channels/{channel_id}/messages");
    for chunk in split_discord_message(content, 1900) {
        let body = serde_json::json!({ "content": chunk });
        let (status, text) =
            discord_request(Method::Post, &url, Some(bot_token), Some(&body)).await?;
        if !(200..=299).contains(&status) {
            return Err(format!("Channel message error ({status}): {text}"));
        }
    }
    Ok(())
}

pub fn slash_commands_json() -> serde_json::Value {
    serde_json::json!([
        {
            "name": "lspe",
            "description": "Listeaza persoanele noi cu feedback de la ultimul /lspe",
            "type": 1
        },
        {
            "name": "lspr",
            "description": "Listeaza proiectele noi cu feedback de la ultimul /lspr",
            "type": 1
        },
        {
            "name": "lstsk",
            "description": "Listeaza task-urile noi cu feedback de la ultimul /lstsk",
            "type": 1
        },
        {
            "name": "choose",
            "description": "Afiseaza feedback-ul filtrat dupa proiect, editie, persoana sau task",
            "type": 1,
            "options": [
                {
                    "name": "project_name",
                    "description": "In cadrul proiectului (ex: FII Practic)",
                    "type": 3,
                    "required": false
                },
                {
                    "name": "project_edition",
                    "description": "Editia (ex: 2024)",
                    "type": 3,
                    "required": false
                },
                {
                    "name": "person",
                    "description": "Feedback pentru persoana (ex: Ion Popescu)",
                    "type": 3,
                    "required": false
                },
                {
                    "name": "task_name",
                    "description": "Tip de task (ex: Postari)",
                    "type": 3,
                    "required": false
                }
            ]
        }
    ])
}

pub async fn register_slash_commands(
    bot_token: &str,
    app_id: &str,
    guild_id: Option<&str>,
) -> Result<String, String> {
    let payload = slash_commands_json();

    if let Some(gid) = guild_id.filter(|s| !s.trim().is_empty()) {
        let guild_url =
            format!("https://discord.com/api/v10/applications/{app_id}/guilds/{gid}/commands");
        let (status, text) =
            discord_request(Method::Put, &guild_url, Some(bot_token), Some(&payload)).await?;
        if (200..=299).contains(&status) {
            return Ok(format!("Registered slash commands in guild {gid}"));
        }
        if status != 403 {
            return Err(format!("Guild command registration error ({status}): {text}"));
        }
    }

    let global_url = format!("https://discord.com/api/v10/applications/{app_id}/commands");
    let (status, text) =
        discord_request(Method::Put, &global_url, Some(bot_token), Some(&payload)).await?;
    if (200..=299).contains(&status) {
        Ok("Registered slash commands globally".to_string())
    } else {
        Err(format!("Global command registration error ({status}): {text}"))
    }
}
