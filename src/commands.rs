use crate::sheets::{fetch_column_counts, fetch_feedbacks};
use crate::types::{Context, Error};

pub async fn check_eligibility(ctx: &Context<'_>) -> bool {
    let mut target_matched = false;
    
    for role in ctx.author().roles().await?.iter() {
        if role.name == "PR&Media" {
            target_matched = true;
            break;
        }
    }

    if !target_matched {
        ctx.say("Nu esti din prm deci nu ai voie sa accesezi asta.").await?;
    }

    target_matched
}

#[poise::command(slash_command)]
pub async fn lspe(ctx: Context<'_>) -> Result<(), Error> {

    if check_eligibility(&ctx).await == false {
        return Err(Error::from("User not authorized"));
    }

    ctx.defer().await?;
    let data = ctx.data();
    let counts = fetch_column_counts(&data.hub, &data.spreadsheet_id, "ce persoana").await?;

    if counts.is_empty() {
        ctx.say("No entries found for persons.").await?;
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

    if check_eligibility(&ctx).await == false {
        return Err(Error::from("User not authorized"));
    }

    ctx.defer().await?;
    let data = ctx.data();
    let counts = fetch_column_counts(&data.hub, &data.spreadsheet_id, "In cadrul proiectului:").await?;

    if counts.is_empty() {
        ctx.say("No entries found for projects.").await?;
    } else {
        let mut response = String::new();
        for (project, count) in counts {
            response.push_str(&format!("{} {}\n", project, count));
        }
        ctx.say(response).await?;
    }
    Ok(())
}

#[poise::command(slash_command)]
pub async fn ls(
    ctx: Context<'_>,
    #[description = "query optional "] query: Option<String>,
) -> Result<(), Error> {

    if check_eligibility(&ctx).await == false {
        return Err(Error::from("User not authorized"));
    }

    ctx.defer().await?;
    let data = ctx.data();
    let target_query = query.as_deref().unwrap_or("General");
    let feedbacks = fetch_feedbacks(&data.hub, &data.spreadsheet_id, target_query).await?;

    if feedbacks.is_empty() {
        ctx.say(format!("Nu exista feedback pentru '{}'.", target_query)).await?;
    } else {
        let mut response = String::new();
        for (i, fb) in feedbacks.iter().enumerate() {
            response.push_str(&format!("{}. {}\n", i + 1, fb));
        }
        ctx.say(response).await?;
    }
    Ok(())
}

#[poise::command(slash_command)]
pub async fn choose(
    ctx: Context<'_>,
    #[description = "alege o sursa de feedback: /choose John Doe     /choose FII Practic"] target: String,
) -> Result<(), Error> {

    if check_eligibility(&ctx).await == false {
        return Err(Error::from("User not authorized"));
    }

    ctx.defer().await?;
    let data = ctx.data();
    let feedbacks = fetch_feedbacks(&data.hub, &data.spreadsheet_id, &target).await?;

    if feedbacks.is_empty() {
        ctx.say(format!("Nu exista feedback despre '{}'.", target)).await?;
    } else {
        let mut response = format!("**feedback pentru {}:**\n", target);
        for (i, fb) in feedbacks.iter().enumerate() {
            response.push_str(&format!("{}. {}\n", i + 1, fb));
        }
        ctx.say(response).await?;
    }
    Ok(())
}
