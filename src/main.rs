mod commands;
mod sheets;
mod types;

use google_sheets4::{hyper_rustls, yup_oauth2, Sheets};
use poise::serenity_prelude as serenity;
use std::env;
use types::Data;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls crypto provider");

    dotenvy::dotenv().ok();

    let spreadsheet_id = env::var("SPREADSHEET_ID")
        .expect("SPREADSHEET_ID must be set in .env");
    let credentials = env::var("GOOGLE_APPLICATION_CREDENTIALS")
        .expect("GOOGLE_APPLICATION_CREDENTIALS must be set in .env or environment");
    let token = env::var("BOT_TOKEN")
        .expect("BOT_TOKEN must be set in .env");

    let secret = if credentials.trim_start().starts_with('{') {
        yup_oauth2::parse_service_account_key(credentials)?
    } else {
        yup_oauth2::read_service_account_key(credentials).await?
    };
    let auth = yup_oauth2::ServiceAccountAuthenticator::builder(secret)
        .build()
        .await?;

    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_native_roots()?
        .https_or_http()
        .enable_http1()
        .build();

    let client = hyper_util::client::legacy::Client::builder(
        hyper_util::rt::TokioExecutor::new()
    )
    .build(connector);

    let hub = std::sync::Arc::new(Sheets::new(client, auth));

    let options = poise::FrameworkOptions {
        commands: vec![
            commands::lspe(),
            commands::lspr(),
            commands::lstsk(),
            commands::choose(),
        ],
        ..Default::default()
    };

    let framework = poise::Framework::builder()
        .options(options)
        .setup(move |ctx, _ready, framework| {
            Box::pin(async move {
                if let Ok(guild_id_str) = env::var("GUILD_ID") {
                    if let Ok(guild_id_u64) = guild_id_str.trim().parse::<u64>() {
                        let guild_id = serenity::GuildId::new(guild_id_u64);
                        poise::builtins::register_in_guild(ctx, &framework.options().commands, guild_id).await?;
                        println!("Registered slash commands instantly in guild {}!", guild_id);
                    } else {
                        poise::builtins::register_globally(ctx, &framework.options().commands).await?;
                        println!("Discord bot online and slash commands registered globally!");
                    }
                } else {
                    poise::builtins::register_globally(ctx, &framework.options().commands).await?;
                    println!("Discord bot online and slash commands registered globally!");
                }

                if let Ok(ch_str) = env::var("NOTIFICATION_CHANNEL_ID")
                    && let Ok(ch_id) = ch_str.trim().parse::<u64>()
                {
                    let http = ctx.http.clone();
                    let hub_clone = hub.clone();
                    let sheet_id_clone = spreadsheet_id.clone();
                    let channel = serenity::ChannelId::new(ch_id);

                    tokio::spawn(async move {
                        sheets::start_feedback_notifier(http, hub_clone, sheet_id_clone, channel).await;
                    });
                }

                Ok(Data {
                    hub,
                    spreadsheet_id,
                    last_lspe_row: std::sync::Mutex::new(0),
                    last_lspr_row: std::sync::Mutex::new(0),
                    last_lstsk_row: std::sync::Mutex::new(0),
                })
            })
        })
        .build();

    let intents = serenity::GatewayIntents::non_privileged();
    let mut discord_client = serenity::ClientBuilder::new(token, intents)
        .framework(framework)
        .await?;

    discord_client.start().await?;

    Ok(())
}