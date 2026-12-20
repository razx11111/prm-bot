pub mod commands;
pub mod discord;
pub mod sheets;

use crate::commands::{execute_command, get_env_var, poll_and_notify_feedback};
use crate::discord::{edit_deferred_response, register_slash_commands, verify_discord_signature, DiscordInteraction};
use worker::{console_error, event, Context, Env, Method, Request, Response, Result, ScheduleContext, ScheduledEvent};

#[event(fetch)]
pub async fn fetch(mut req: Request, env: Env, ctx: Context) -> Result<Response> {
    let path = req.path();

    if req.method() == Method::Get && path == "/" {
        return Response::ok("pmr-bot Cloudflare Worker is online.");
    }

    if req.method() == Method::Post && path == "/register" {
        let Some(bot_token) = get_env_var(&env, "BOT_TOKEN") else {
            return Response::error("BOT_TOKEN not configured", 500);
        };
        let auth_header = req.headers().get("Authorization").ok().flatten().unwrap_or_default();
        if auth_header != format!("Bearer {bot_token}") {
            return Response::error("Unauthorized", 401);
        }
        let Some(app_id) = get_env_var(&env, "BOT_APPLICATION_ID") else {
            return Response::error("BOT_APPLICATION_ID not configured", 500);
        };
        let guild_id = get_env_var(&env, "GUILD_ID");
        return match register_slash_commands(&bot_token, &app_id, guild_id.as_deref()).await {
            Ok(msg) => Response::from_json(&serde_json::json!({ "ok": true, "message": msg })),
            Err(e) => Response::error(e, 500),
        };
    }

    if req.method() != Method::Post {
        return Response::error("Method Not Allowed", 405);
    }

    let Some(public_key) = get_env_var(&env, "BOT_PUBLIC_KEY") else {
        return Response::error("BOT_PUBLIC_KEY not configured", 500);
    };

    let signature = req
        .headers()
        .get("X-Signature-Ed25519")
        .ok()
        .flatten()
        .unwrap_or_default();
    let timestamp = req
        .headers()
        .get("X-Signature-Timestamp")
        .ok()
        .flatten()
        .unwrap_or_default();

    if signature.is_empty() || timestamp.is_empty() {
        return Response::error("invalid request signature", 401);
    }

    let body = req.bytes().await?;
    if !verify_discord_signature(&public_key, &signature, &timestamp, &body) {
        return Response::error("invalid request signature", 401);
    }

    let interaction: DiscordInteraction = match serde_json::from_slice(&body) {
        Ok(i) => i,
        Err(e) => return Response::error(format!("Invalid interaction JSON: {e}"), 400),
    };

    match interaction.kind {
        // PING
        1 => Response::from_json(&serde_json::json!({ "type": 1 })),
        // APPLICATION_COMMAND
        2 => {
            let app_id = interaction
                .application_id
                .clone()
                .or_else(|| get_env_var(&env, "BOT_APPLICATION_ID"))
                .unwrap_or_default();
            let Some(interaction_token) = interaction.token.clone() else {
                return Response::error("Missing interaction token", 400);
            };

            let env_clone = env.clone();
            ctx.wait_until(async move {
                let reply = execute_command(&env_clone, &interaction).await;
                if let Err(e) = edit_deferred_response(&app_id, &interaction_token, &reply).await {
                    console_error!("Failed to edit deferred response: {e}");
                }
            });

            Response::from_json(&serde_json::json!({ "type": 5 }))
        }
        _ => Response::error("Unsupported interaction type", 400),
    }
}

#[event(scheduled)]
pub async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    if let Err(e) = poll_and_notify_feedback(&env).await {
        console_error!("Feedback notifier error: {e}");
    }
}

#[cfg(test)]
mod tests {
    use crate::commands::is_prm_role_name;
    use crate::discord::{split_discord_message, verify_discord_signature};
    use crate::sheets::{
        parse_column_counts_since, parse_feedbacks, parse_project_edition_counts_since,
    };
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;

    fn sample_sheet() -> Vec<Vec<serde_json::Value>> {
        vec![
            vec![
                json!("Timestamp"),
                json!("Feedback pentru persoana:"),
                json!("Editia:"),
                json!("In cadrul proiectului:"),
                json!("Tip de task:"),
                json!("Feedback:"),
            ],
            vec![
                json!("2026-01-01"),
                json!("Ion Popescu"),
                json!("2024"),
                json!("FII Practic"),
                json!("Postari"),
                json!("Super postare!"),
            ],
            vec![
                json!("2026-01-02"),
                json!("Departamentul IT"),
                json!("2024"),
                json!("Departamentul IT"),
                json!("Stories"),
                json!("Ignorat"),
            ],
            vec![
                json!("2026-01-03"),
                json!("Maria Ionescu"),
                json!("2025"),
                json!("FII Code"),
                json!("Postari"),
                json!("Foarte bine!"),
            ],
        ]
    }

    #[test]
    fn test_parse_column_counts_since_watermarks_and_it_skip() {
        let rows = sample_sheet();

        let (counts_first, max1) = parse_column_counts_since(&rows, "Feedback pentru persoana", 0);
        assert_eq!(max1, 3);
        assert_eq!(counts_first.get("Ion Popescu"), Some(&1));
        assert_eq!(counts_first.get("Maria Ionescu"), Some(&1));
        assert_eq!(counts_first.get("Departamentul IT"), None);

        let (counts_second, max2) = parse_column_counts_since(&rows, "Tip de task", max1);
        assert_eq!(max2, 3);
        assert!(counts_second.is_empty());

        let mut rows_extended = rows;
        rows_extended.push(vec![
            json!("2026-01-04"),
            json!("Ion Popescu"),
            json!("2025"),
            json!("FII Code"),
            json!("Reels"),
            json!("Tare!"),
        ]);
        let (counts_third, max3) = parse_column_counts_since(&rows_extended, "Tip de task", max2);
        assert_eq!(max3, 4);
        assert_eq!(counts_third.get("Reels"), Some(&1));
        assert_eq!(counts_third.get("Postari"), None);
    }

    #[test]
    fn test_parse_project_edition_counts_since() {
        let rows = sample_sheet();
        let (counts, max_row) = parse_project_edition_counts_since(&rows, 0);
        assert_eq!(max_row, 3);
        assert_eq!(
            counts.get(&("FII Practic".to_string(), "2024".to_string())),
            Some(&1)
        );
        assert_eq!(
            counts.get(&("FII Code".to_string(), "2025".to_string())),
            Some(&1)
        );
        assert_eq!(counts.len(), 2);
    }

    #[test]
    fn test_parse_feedbacks_task_only_and_combined() {
        let rows = sample_sheet();
        let by_task = parse_feedbacks(&rows, None, None, None, Some("Postari"), None);
        assert_eq!(by_task, vec!["Super postare!", "Foarte bine!"]);

        let combined = parse_feedbacks(
            &rows,
            Some("FII Practic"),
            Some("2024"),
            Some("Ion Popescu"),
            None,
            None,
        );
        assert_eq!(combined, vec!["Super postare!"]);
    }

    #[test]
    fn test_verify_discord_signature() {
        let secret_bytes = [7u8; 32];
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let pk_hex = hex::encode(signing_key.verifying_key().to_bytes());
        let timestamp = "1700000000";
        let body = br#"{"type":1}"#;
        let msg = [timestamp.as_bytes(), body.as_slice()].concat();
        let sig_hex = hex::encode(signing_key.sign(&msg).to_bytes());

        assert!(verify_discord_signature(&pk_hex, &sig_hex, timestamp, body));
        assert!(!verify_discord_signature(
            &pk_hex,
            &sig_hex,
            timestamp,
            br#"{"type":2}"#
        ));
    }

    #[test]
    fn test_split_discord_message() {
        let text = "line1\nline2\nline3\n";
        let chunks = split_discord_message(text, 12);
        assert_eq!(chunks, vec!["line1\nline2\n", "line3\n"]);
    }

    #[test]
    fn test_is_prm_role_name() {
        assert!(is_prm_role_name("PR&Media"));
        assert!(is_prm_role_name("PR & Media"));
        assert!(is_prm_role_name("prm"));
        assert!(!is_prm_role_name("IT"));
    }
}
