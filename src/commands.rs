use crate::discord::{fetch_guild_roles, send_channel_message, DiscordInteraction};
use crate::sheets::{
    fetch_sheet_rows, get_google_access_token, parse_all_feedback_rows,
    parse_column_counts_since, parse_feedbacks, parse_project_edition_counts_since,
};
use std::collections::HashMap;
use worker::kv::KvStore;
use worker::Env;

pub fn get_env_var(env: &Env, name: &str) -> Option<String> {
    env.secret(name)
        .or_else(|_| env.var(name))
        .ok()
        .map(|v| v.to_string().trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn is_prm_role_name(name: &str) -> bool {
    let r_clean = name.to_lowercase().replace(' ', "");
    r_clean == "pr&media"
        || (r_clean.contains("pr") && r_clean.contains("media"))
        || r_clean == "prm"
}

pub async fn check_eligibility(env: &Env, interaction: &DiscordInteraction) -> Result<(), String> {
    let member = match interaction.member.as_ref() {
        Some(m) => m,
        None => return Err("Nu am putut verifica membru.".to_string()),
    };

    if let Some(target_id_str) = get_env_var(env, "PRM_ROLE_ID").or_else(|| get_env_var(env, "PR_ROLE_ID"))
        && member.roles.iter().any(|id| id == target_id_str.trim())
    {
        return Ok(());
    }

    let mut roles_map: HashMap<String, String> = HashMap::new();
    let mut fetch_err_msg = String::new();

    if let Some(guild_id) = interaction.guild_id.as_deref() {
        if let Some(bot_token) = get_env_var(env, "BOT_TOKEN") {
            match fetch_guild_roles(&bot_token, guild_id).await {
                Ok(roles_vec) => {
                    for r in roles_vec {
                        roles_map.insert(r.id, r.name);
                    }
                }
                Err(e) => {
                    fetch_err_msg = format!("HTTP err: {e}");
                }
            }
        } else {
            fetch_err_msg = "BOT_TOKEN not configured".to_string();
        }
    } else {
        fetch_err_msg = "No guild_id found in context".to_string();
    }

    for role_id in &member.roles {
        if let Some(role_name) = roles_map.get(role_id)
            && is_prm_role_name(role_name)
        {
            return Ok(());
        }
    }

    let user_roles_str = member
        .roles
        .iter()
        .map(|id| {
            roles_map
                .get(id)
                .map(|name| format!("'{name}'"))
                .unwrap_or_else(|| format!("ID:{id}"))
        })
        .collect::<Vec<_>>()
        .join(", ");

    if fetch_err_msg.is_empty() {
        Err(format!(
            "Nu esti din prm deci nu ai voie sa accesezi asta. (Roluri detectate: [{user_roles_str}])"
        ))
    } else {
        Err(format!(
            "Nu esti din prm deci nu ai voie sa accesezi asta. (Roluri: [{user_roles_str}], Eroare preluare roluri: {fetch_err_msg})"
        ))
    }
}

async fn read_kv_usize(kv: &KvStore, key: &str) -> usize {
    kv.get(key)
        .text()
        .await
        .ok()
        .flatten()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(0)
}

async fn write_kv_usize(kv: &KvStore, key: &str, val: usize) -> Result<(), String> {
    let put = kv
        .put(key, val.to_string())
        .map_err(|e| format!("KV put build error: {e:?}"))?;
    put.execute()
        .await
        .map_err(|e| format!("KV put execute error: {e:?}"))
}

pub async fn execute_command(env: &Env, interaction: &DiscordInteraction) -> String {
    if let Err(denial) = check_eligibility(env, interaction).await {
        return denial;
    }

    let Some(data) = interaction.data.as_ref() else {
        return "Comanda invalida.".to_string();
    };

    let Some(spreadsheet_id) = get_env_var(env, "SPREADSHEET_ID") else {
        return "Eroare: SPREADSHEET_ID nu este configurat.".to_string();
    };
    let Some(creds) = get_env_var(env, "GOOGLE_APPLICATION_CREDENTIALS") else {
        return "Eroare: GOOGLE_APPLICATION_CREDENTIALS nu este configurat.".to_string();
    };
    let kv = match env.kv("BOT_STATE") {
        Ok(store) => store,
        Err(e) => return format!("Eroare KV BOT_STATE: {e:?}"),
    };

    let access_token = match get_google_access_token(&creds, Some(&kv)).await {
        Ok(t) => t,
        Err(e) => return format!("Eroare autentificare Google: {e}"),
    };

    let rows = match fetch_sheet_rows(&access_token, &spreadsheet_id).await {
        Ok(r) => r,
        Err(e) => return format!("Eroare citire Google Sheets: {e}"),
    };

    match data.name.as_str() {
        "lspe" => {
            let since_row = read_kv_usize(&kv, "last_lspe_row").await;
            let (counts, new_max_row) =
                parse_column_counts_since(&rows, "Feedback pentru persoana", since_row);
            if let Err(e) = write_kv_usize(&kv, "last_lspe_row", new_max_row).await {
                return format!("Eroare salvare stare: {e}");
            }

            if counts.is_empty() {
                if since_row == 0 {
                    "No entries found for persons.".to_string()
                } else {
                    "Nu au aparut persoane noi de la ultimul /lspe.".to_string()
                }
            } else {
                let mut response = String::new();
                for (person, count) in counts {
                    response.push_str(&format!("{person} {count}\n"));
                }
                response
            }
        }
        "lspr" => {
            let since_row = read_kv_usize(&kv, "last_lspr_row").await;
            let (counts, new_max_row) = parse_project_edition_counts_since(&rows, since_row);
            if let Err(e) = write_kv_usize(&kv, "last_lspr_row", new_max_row).await {
                return format!("Eroare salvare stare: {e}");
            }

            if counts.is_empty() {
                if since_row == 0 {
                    "No entries found for projects.".to_string()
                } else {
                    "Nu au aparut proiecte noi de la ultimul /lspr.".to_string()
                }
            } else {
                let mut response = String::new();
                for ((project, edition), count) in counts {
                    if edition.is_empty() {
                        response.push_str(&format!("{project} {count}\n"));
                    } else {
                        response.push_str(&format!("{project} {edition} {count}\n"));
                    }
                }
                response
            }
        }
        "lstsk" => {
            let since_row = read_kv_usize(&kv, "last_lstsk_row").await;
            let (counts, new_max_row) = parse_column_counts_since(&rows, "Tip de task", since_row);
            if let Err(e) = write_kv_usize(&kv, "last_lstsk_row", new_max_row).await {
                return format!("Eroare salvare stare: {e}");
            }

            if counts.is_empty() {
                if since_row == 0 {
                    "No entries found for task types.".to_string()
                } else {
                    "Nu au aparut task-uri noi de la ultimul /lstsk.".to_string()
                }
            } else {
                let mut response = String::new();
                for (task_type, count) in counts {
                    response.push_str(&format!("{task_type} {count}\n"));
                }
                response
            }
        }
        "choose" => {
            let project_name = data.get_string_option("project_name");
            let project_edition = data.get_string_option("project_edition");
            let person = data.get_string_option("person");
            let task_name = data.get_string_option("task_name");

            let feedbacks = parse_feedbacks(
                &rows,
                project_name.as_deref(),
                project_edition.as_deref(),
                person.as_deref(),
                task_name.as_deref(),
                None,
            );

            let mut criteria = Vec::new();
            if let Some(ref p) = project_name {
                criteria.push(format!("proiect: '{p}'"));
            }
            if let Some(ref e) = project_edition {
                criteria.push(format!("editia: '{e}'"));
            }
            if let Some(ref pers) = person {
                criteria.push(format!("persoana: '{pers}'"));
            }
            if let Some(ref t) = task_name {
                criteria.push(format!("task: '{t}'"));
            }

            if feedbacks.is_empty() {
                if criteria.is_empty() {
                    "Nu ati specificat niciun filtru pentru comanda /choose.".to_string()
                } else {
                    format!("Nu exista feedback pentru {}.", criteria.join(", "))
                }
            } else {
                let mut response = if criteria.is_empty() {
                    "**Feedback:**\n".to_string()
                } else {
                    format!("**Feedback pentru ({}):**\n", criteria.join(", "))
                };
                for (i, fb) in feedbacks.iter().enumerate() {
                    response.push_str(&format!("{}. {}\n", i + 1, fb));
                }
                response
            }
        }
        _ => "Comanda necunoscuta.".to_string(),
    }
}

pub async fn poll_and_notify_feedback(env: &Env) -> Result<(), String> {
    let Some(channel_id) = get_env_var(env, "NOTIFICATION_CHANNEL_ID") else {
        return Ok(());
    };
    let bot_token = get_env_var(env, "BOT_TOKEN")
        .ok_or_else(|| "BOT_TOKEN not configured".to_string())?;
    let spreadsheet_id = get_env_var(env, "SPREADSHEET_ID")
        .ok_or_else(|| "SPREADSHEET_ID not configured".to_string())?;
    let creds = get_env_var(env, "GOOGLE_APPLICATION_CREDENTIALS")
        .ok_or_else(|| "GOOGLE_APPLICATION_CREDENTIALS not configured".to_string())?;

    let kv = env
        .kv("BOT_STATE")
        .map_err(|e| format!("KV BOT_STATE error: {e:?}"))?;

    let access_token = get_google_access_token(&creds, Some(&kv)).await?;
    let rows = fetch_sheet_rows(&access_token, &spreadsheet_id).await?;
    let current_rows = parse_all_feedback_rows(&rows);
    let current_count = current_rows.len();

    let prev = kv
        .get("last_seen_feedback_count")
        .text()
        .await
        .map_err(|e| format!("KV get error: {e:?}"))?;

    let Some(prev_str) = prev else {
        // First run: record current count without spamming existing rows.
        write_kv_usize(&kv, "last_seen_feedback_count", current_count).await?;
        return Ok(());
    };

    let last_seen_count = prev_str.trim().parse::<usize>().unwrap_or(current_count);

    if current_count > last_seen_count {
        for row in &current_rows[last_seen_count..current_count] {
            let time_str = if row.timestamp.trim().is_empty() {
                String::new()
            } else {
                format!(" ({})", row.timestamp.trim())
            };
            let msg = format!(
                "🔔 **Feedback Nou Primit!**{time_str}\n**Persoana:** {}\n**Proiect:** {} ({})\n**Feedback:**\n> {}",
                row.person, row.project, row.edition, row.feedback
            );
            send_channel_message(&bot_token, &channel_id, &msg).await?;
        }
        write_kv_usize(&kv, "last_seen_feedback_count", current_count).await?;
    } else if current_count < last_seen_count {
        write_kv_usize(&kv, "last_seen_feedback_count", current_count).await?;
    }

    Ok(())
}
