use crate::sheets::{fetch_column_counts_since, fetch_feedbacks, fetch_project_edition_counts_since};
use crate::types::{Context, Error};

pub async fn check_eligibility(ctx: &Context<'_>) -> Result<bool, Error> {
    let member = match ctx.author_member().await {
        Some(m) => m,
        None => {
            ctx.say("Nu am putut verifica membru.").await?;
            return Ok(false);
        }
    };

    let mut roles_map = std::collections::HashMap::new();
    let mut fetch_err_msg = String::new();

    if let Some(guild) = ctx.guild() {
        roles_map = guild.roles.clone();
    } else if let Some(partial_guild) = ctx.partial_guild().await {
        roles_map = partial_guild.roles;
    } else if let Some(guild_id) = ctx.guild_id() {
        match ctx.http().get_guild_roles(guild_id).await {
            Ok(roles_vec) => {
                for r in roles_vec {
                    roles_map.insert(r.id, r);
                }
            }
            Err(e) => {
                fetch_err_msg = format!("HTTP err: {:?}", e);
            }
        }
    } else {
        fetch_err_msg = "No guild_id found in context".to_string();
    }

    let mut target_matched = false;

    if let Some(target_id_str) = std::env::var("PRM_ROLE_ID").or_else(|_| std::env::var("PR_ROLE_ID")).ok() {
        if member.roles.iter().any(|id| id.to_string() == target_id_str.trim()) {
            target_matched = true;
        }
    }

    if !target_matched {
        for role_id in &member.roles {
            if let Some(role) = roles_map.get(role_id) {
                let r_clean = role.name.to_lowercase().replace(' ', "");
                if r_clean == "pr&media"
                    || (r_clean.contains("pr") && r_clean.contains("media"))
                    || r_clean == "prm"
                {
                    target_matched = true;
                    break;
                }
            }
        }
    }

    if !target_matched {
        let user_roles_str = member
            .roles
            .iter()
            .map(|id| {
                roles_map
                    .get(id)
                    .map(|r| format!("'{}'", r.name))
                    .unwrap_or_else(|| format!("ID:{}", id))
            })
            .collect::<Vec<_>>()
            .join(", ");

        if fetch_err_msg.is_empty() {
            ctx.say(format!(
                "Nu esti din prm deci nu ai voie sa accesezi asta. (Roluri detectate: [{}])",
                user_roles_str
            ))
            .await?;
        } else {
            ctx.say(format!(
                "Nu esti din prm deci nu ai voie sa accesezi asta. (Roluri: [{}], Eroare preluare roluri: {})",
                user_roles_str, fetch_err_msg
            ))
            .await?;
        }
    }

    Ok(target_matched)
}

#[poise::command(slash_command)]
pub async fn lspe(ctx: Context<'_>) -> Result<(), Error> {
    if !check_eligibility(&ctx).await? {
        return Ok(());
    }

    ctx.defer().await?;
    let data = ctx.data();

    let since_row = {
        let guard = data.last_lspe_row.lock().unwrap();
        *guard
    };

    let (counts, new_max_row) = fetch_column_counts_since(
        &data.hub,
        &data.spreadsheet_id,
        "Feedback pentru persoana",
        since_row,
    )
    .await?;

    {
        let mut guard = data.last_lspe_row.lock().unwrap();
        *guard = new_max_row;
    }

    if counts.is_empty() {
        if since_row == 0 {
            ctx.say("No entries found for persons.").await?;
        } else {
            ctx.say("Nu au aparut persoane noi de la ultimul /lspe.").await?;
        }
    } else {
        let mut response = String::new();
        for (person, count) in counts {
            response.push_str(&format!("{} {}\n", person, count));
        }
        ctx.say(response).await?;
    }
    Ok(())
}

#[poise::command(slash_command)]
pub async fn lspr(ctx: Context<'_>) -> Result<(), Error> {
    if !check_eligibility(&ctx).await? {
        return Ok(());
    }

    ctx.defer().await?;
    let data = ctx.data();

    let since_row = {
        let guard = data.last_lspr_row.lock().unwrap();
        *guard
    };

    let (counts, new_max_row) = fetch_project_edition_counts_since(
        &data.hub,
        &data.spreadsheet_id,
        since_row,
    )
    .await?;

    {
        let mut guard = data.last_lspr_row.lock().unwrap();
        *guard = new_max_row;
    }

    if counts.is_empty() {
        if since_row == 0 {
            ctx.say("No entries found for projects.").await?;
        } else {
            ctx.say("Nu au aparut proiecte noi de la ultimul /lspr.").await?;
        }
    } else {
        let mut response = String::new();
        for ((project, edition), count) in counts {
            if edition.is_empty() {
                response.push_str(&format!("{} {}\n", project, count));
            } else {
                response.push_str(&format!("{} {} {}\n", project, edition, count));
            }
        }
        ctx.say(response).await?;
    }
    Ok(())
}

#[poise::command(slash_command)]
pub async fn lstsk(ctx: Context<'_>) -> Result<(), Error> {
    if !check_eligibility(&ctx).await? {
        return Ok(());
    }

    ctx.defer().await?;
    let data = ctx.data();

    let since_row = {
        let guard = data.last_lstsk_row.lock().unwrap();
        *guard
    };

    let (counts, new_max_row) = fetch_column_counts_since(
        &data.hub,
        &data.spreadsheet_id,
        "Tip de task",
        since_row,
    )
    .await?;

    {
        let mut guard = data.last_lstsk_row.lock().unwrap();
        *guard = new_max_row;
    }

    if counts.is_empty() {
        if since_row == 0 {
            ctx.say("No entries found for task types.").await?;
        } else {
            ctx.say("Nu au aparut task-uri noi de la ultimul /lstsk.").await?;
        }
    } else {
        let mut response = String::new();
        for (task_type, count) in counts {
            response.push_str(&format!("{} {}\n", task_type, count));
        }
        ctx.say(response).await?;
    }
    Ok(())
}

#[poise::command(slash_command)]
pub async fn choose(
    ctx: Context<'_>,
    #[description = "In cadrul proiectului (ex: FII Practic)"] project_name: Option<String>,
    #[description = "Editia (ex: 2024)"] project_edition: Option<String>,
    #[description = "Feedback pentru persoana (ex: Ion Popescu)"] person: Option<String>,
    #[description = "Tip de task (ex: Postari)"] task_name: Option<String>,
) -> Result<(), Error> {
    if !check_eligibility(&ctx).await? {
        return Ok(());
    }

    ctx.defer().await?;
    let data = ctx.data();
    let feedbacks = fetch_feedbacks(
        &data.hub,
        &data.spreadsheet_id,
        project_name.as_deref(),
        project_edition.as_deref(),
        person.as_deref(),
        task_name.as_deref(),
        None,
    )
    .await?;

    let mut criteria = Vec::new();
    if let Some(ref p) = project_name {
        criteria.push(format!("proiect: '{}'", p));
    }
    if let Some(ref e) = project_edition {
        criteria.push(format!("editia: '{}'", e));
    }
    if let Some(ref pers) = person {
        criteria.push(format!("persoana: '{}'", pers));
    }
    if let Some(ref t) = task_name {
        criteria.push(format!("task: '{}'", t));
    }

    if feedbacks.is_empty() {
        if criteria.is_empty() {
            ctx.say("Nu ati specificat niciun filtru pentru comanda /choose.").await?;
        } else {
            ctx.say(format!("Nu exista feedback pentru {}.", criteria.join(", "))).await?;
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
        ctx.say(response).await?;
    }
    Ok(())
}